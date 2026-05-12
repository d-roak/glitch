//! End-to-end tests with a fake `Exchange` connector and a mock `Broker`.
//! Validates both halves of the aggregator: data path (subscribe →
//! rename) and order path (intent → broker request).

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use glitch_aggregator::{
    static_ref_prices, AggregatedEvent, Aggregator, AggregatorError, BrokerMap, RoutingPolicy,
    SymbolMap, Universe,
};
use glitch_core::{MarketEvent, Quote, Side, Symbol, Venue};
use glitch_data_core::{ConnectorConfig, DataError, Exchange};
use glitch_execution::{
    error::ExecutionError, Broker, ExecOrderType, OpenOrder, OrderRequest, OrderResponse,
};
use glitch_risk::{IntentKind, OrderIntent, SizeSpec, Tif};
use rust_decimal::Decimal;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

// ── Fakes ──────────────────────────────────────────────────────────────

struct FakeExchange {
    name: &'static str,
    events: Vec<MarketEvent>,
}

impl FakeExchange {
    fn binance_btc_quote() -> Self {
        let q = Quote {
            venue: Venue::Binance,
            symbol: Symbol::new("BTC", "USDT"),
            bid_price: d("49995"),
            bid_qty: d("0.5"),
            ask_price: d("50005"),
            ask_qty: d("0.5"),
            timestamp: Utc::now(),
        };
        Self {
            name: "fake-binance",
            events: vec![MarketEvent::QuoteUpdate(q)],
        }
    }
}

impl Exchange for FakeExchange {
    fn name(&self) -> &str {
        self.name
    }

    fn start(
        &self,
        _config: ConnectorConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>> {
        let events = self.events.clone();
        tokio::spawn(async move {
            // Yield once so subscribers can attach to the per-asset channel
            // before the rename loop runs.
            tokio::time::sleep(Duration::from_millis(50)).await;
            for ev in events {
                let _ = tx.send(ev);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            // Keep the connector "running" so the rename loop stays alive.
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        })
    }
}

struct RecordingBroker {
    venue: Venue,
    captured: StdMutex<Vec<OrderRequest>>,
}

impl RecordingBroker {
    fn new(venue: Venue) -> Arc<Self> {
        Arc::new(Self {
            venue,
            captured: StdMutex::new(Vec::new()),
        })
    }
    fn captured(&self) -> Vec<OrderRequest> {
        self.captured.lock().unwrap().clone()
    }
}

#[async_trait]
impl Broker for RecordingBroker {
    fn venue(&self) -> Venue {
        self.venue
    }
    async fn place_order(&self, order: OrderRequest) -> Result<OrderResponse, ExecutionError> {
        self.captured.lock().unwrap().push(order);
        Ok(OrderResponse {
            order_id: "mock-1".into(),
            status: "matched".into(),
            error_code: None,
        })
    }
    async fn cancel_order(&self, _: &str) -> Result<(), ExecutionError> {
        Ok(())
    }
    async fn cancel_all(&self) -> Result<(), ExecutionError> {
        Ok(())
    }
    async fn get_open_orders(&self) -> Result<Vec<OpenOrder>, ExecutionError> {
        Ok(vec![])
    }
}

// ── Symbol map from real config file ───────────────────────────────────

fn load_symbols() -> SymbolMap {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("config/symbols.toml");
    SymbolMap::load(&path).expect("config/symbols.toml")
}

fn build_aggregator(
    brokers: BrokerMap,
    exchange: Arc<dyn Exchange>,
    ref_prices: HashMap<String, Decimal>,
) -> Aggregator {
    let mut connectors: HashMap<Venue, Arc<dyn Exchange>> = HashMap::new();
    connectors.insert(Venue::Binance, exchange);
    Aggregator::new(
        load_symbols(),
        RoutingPolicy::default(),
        brokers,
        static_ref_prices(ref_prices),
        connectors,
    )
}

// ── Tests ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn loads_symbols_from_config_file() {
    let map = load_symbols();
    assert!(
        map.lookup("BTC").is_some(),
        "BTC must be in config/symbols.toml"
    );
    assert!(map.lookup("ETH").is_some());
    assert!(map.lookup("SOL").is_some());
}

#[tokio::test]
async fn subscribe_renames_events_under_asset_name() {
    let brokers: BrokerMap = HashMap::new();
    let exchange = Arc::new(FakeExchange::binance_btc_quote()) as Arc<dyn Exchange>;
    let agg = build_aggregator(brokers, exchange, HashMap::new());

    let mut rx = agg.subscribe("BTC").await.unwrap();
    let event: AggregatedEvent = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("event must arrive within timeout")
        .expect("aggregator must deliver event");

    assert_eq!(event.asset, "BTC");
    assert_eq!(event.universe, Universe::Spot);
    assert_eq!(event.venue_used, Venue::Binance);
    match event.inner {
        MarketEvent::QuoteUpdate(q) => {
            // The inner event still carries the venue-native parsed symbol.
            assert_eq!(q.symbol.base, "BTC");
            assert_eq!(q.symbol.quote, "USDT");
        }
        _ => panic!("expected quote"),
    }
}

#[tokio::test]
async fn route_btc_notional_100_goes_to_configured_venue() {
    let broker = RecordingBroker::new(Venue::Binance);
    let mut brokers: BrokerMap = HashMap::new();
    brokers.insert(Venue::Binance, broker.clone() as Arc<dyn Broker>);
    let exchange = Arc::new(FakeExchange::binance_btc_quote()) as Arc<dyn Exchange>;
    let mut prices = HashMap::new();
    prices.insert("BTC".into(), d("50000"));
    let agg = build_aggregator(brokers, exchange, prices);

    let intent = OrderIntent {
        strategy_id: "test".into(),
        asset: "BTC".into(),
        side: Side::Buy,
        size: SizeSpec::NotionalUsd { value: d("100") },
        leverage: None,
        kind: IntentKind::OpenPosition,
        venue_hint: None,
        limit: Some(d("50000")),
        time_in_force: Tif::Gtc,
    };

    let response = agg.route(&intent).await.unwrap();
    assert_eq!(response.order_id, "mock-1");

    let captured = broker.captured();
    assert_eq!(captured.len(), 1);
    let req = &captured[0];
    assert_eq!(req.token_id, "btcusdt", "must use venue-native symbol");
    assert_eq!(req.side, Side::Buy);
    assert_eq!(req.size, d("0.002"), "100 USD / 50000 USD/BTC");
    assert_eq!(req.price, d("50000"));
    assert!(matches!(req.order_type, ExecOrderType::Gtc));
}

#[tokio::test]
async fn route_without_broker_for_venue_errors() {
    let brokers: BrokerMap = HashMap::new();
    let exchange = Arc::new(FakeExchange::binance_btc_quote()) as Arc<dyn Exchange>;
    let agg = build_aggregator(brokers, exchange, HashMap::new());
    let intent = OrderIntent {
        strategy_id: "t".into(),
        asset: "BTC".into(),
        side: Side::Buy,
        size: SizeSpec::BaseQty { value: d("1") },
        leverage: None,
        kind: IntentKind::OpenPosition,
        venue_hint: None,
        limit: Some(d("50000")),
        time_in_force: Tif::Gtc,
    };
    let err = agg.route(&intent).await.unwrap_err();
    assert!(matches!(err, AggregatorError::NoBroker(Venue::Binance)));
}
