//! [`Aggregator`] — the entry point. Holds the symbol map, routing
//! policy, broker registry, and lazily-started data connectors. Two
//! responsibilities:
//!
//! 1. **Data path** — [`Aggregator::subscribe`] returns a per-asset
//!    `broadcast::Receiver<AggregatedEvent>`. On first subscribe for a
//!    venue, the underlying `Exchange` connector is started once with
//!    every symbol mapped to that venue; a per-venue rename task fans
//!    `MarketEvent`s into per-asset broadcast channels.
//! 2. **Order path** — [`Aggregator::route`] resolves the asset, picks
//!    a venue, converts [`SizeSpec`] to a venue-specific base quantity
//!    (using the caller-supplied `RefPriceFn`), builds an
//!    [`OrderRequest`], and dispatches via the registered [`Broker`].

use std::collections::HashMap;
use std::sync::Arc;

use glitch_core::{MarketEvent, Venue};
use glitch_data_core::{ConnectorConfig, DataError, Exchange};
use glitch_execution::{Broker, ExecOrderType, OrderRequest, OrderResponse};
use glitch_risk::{OrderIntent, SizeSpec, Tif};
use rust_decimal::Decimal;
use tokio::sync::{broadcast, Mutex, RwLock};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::asset::AssetRef;
use crate::error::AggregatorError;
use crate::event::AggregatedEvent;
use crate::routing::RoutingPolicy;
use crate::symbol_map::SymbolMap;

/// Broker registry keyed by venue.
pub type BrokerMap = HashMap<Venue, Arc<dyn Broker>>;

/// Reference-price lookup. Aggregator never invents prices; the engine
/// (or test harness) supplies a function the aggregator calls when it
/// needs a quote for size conversion or a fallback limit.
pub type RefPriceFn = Arc<dyn Fn(&str) -> Option<Decimal> + Send + Sync>;

const CHANNEL_CAPACITY: usize = 1024;

struct VenueState {
    /// Kept alive so subscribers added after the connector starts can
    /// still receive events via `sender.subscribe()` (not used today
    /// but cheap to retain).
    _sender: broadcast::Sender<MarketEvent>,
    _connector_task: JoinHandle<Result<(), DataError>>,
    _rename_task: JoinHandle<()>,
}

struct AggregatorInner {
    symbol_map: SymbolMap,
    policy: RoutingPolicy,
    brokers: BrokerMap,
    ref_price: RefPriceFn,
    connectors: HashMap<Venue, Arc<dyn Exchange>>,
    venues: Mutex<HashMap<Venue, VenueState>>,
    per_asset: RwLock<HashMap<String, broadcast::Sender<AggregatedEvent>>>,
}

#[derive(Clone)]
pub struct Aggregator(Arc<AggregatorInner>);

impl Aggregator {
    pub fn new(
        symbol_map: SymbolMap,
        policy: RoutingPolicy,
        brokers: BrokerMap,
        ref_price: RefPriceFn,
        connectors: HashMap<Venue, Arc<dyn Exchange>>,
    ) -> Self {
        Self(Arc::new(AggregatorInner {
            symbol_map,
            policy,
            brokers,
            ref_price,
            connectors,
            venues: Mutex::new(HashMap::new()),
            per_asset: RwLock::new(HashMap::new()),
        }))
    }

    pub fn symbol_map(&self) -> &SymbolMap {
        &self.0.symbol_map
    }

    pub fn asset_ref(&self, name: &str) -> Option<AssetRef> {
        self.0.symbol_map.asset_ref(name)
    }

    /// Subscribe to the user-facing asset name. Starts the underlying
    /// venue connector on first use. Repeat subscribes for the same
    /// asset share one broadcast channel.
    pub async fn subscribe(
        &self,
        asset_name: &str,
    ) -> Result<broadcast::Receiver<AggregatedEvent>, AggregatorError> {
        let entry = self
            .0
            .symbol_map
            .lookup(asset_name)
            .ok_or_else(|| AggregatorError::UnknownAsset(asset_name.to_string()))?;
        let routing = self.0.policy.select(entry, None)?;
        let venue = routing.venue;

        self.ensure_venue_running(venue).await?;

        let mut per = self.0.per_asset.write().await;
        let sender = per
            .entry(asset_name.to_string())
            .or_insert_with(|| broadcast::channel::<AggregatedEvent>(CHANNEL_CAPACITY).0);
        Ok(sender.subscribe())
    }

    async fn ensure_venue_running(&self, venue: Venue) -> Result<(), AggregatorError> {
        let mut venues = self.0.venues.lock().await;
        if venues.contains_key(&venue) {
            return Ok(());
        }

        let connector = self.0.connectors.get(&venue).ok_or_else(|| {
            AggregatorError::Config(format!("no connector registered for venue {venue}"))
        })?;
        let symbols = self.0.symbol_map.symbols_for_venue(venue);
        if symbols.is_empty() {
            return Err(AggregatorError::Config(format!(
                "symbol map has no entries for venue {venue}"
            )));
        }
        debug!(venue = %venue, count = symbols.len(), "starting data connector");

        let (tx, rx) = broadcast::channel::<MarketEvent>(CHANNEL_CAPACITY);
        let connector_task = connector.start(ConnectorConfig { symbols }, tx.clone());
        let rename_task = spawn_rename_loop(Arc::clone(&self.0), rx);

        venues.insert(
            venue,
            VenueState {
                _sender: tx,
                _connector_task: connector_task,
                _rename_task: rename_task,
            },
        );
        Ok(())
    }

    /// Route an order intent to the venue chosen by policy (or
    /// `intent.venue_hint`), convert the size to venue-native units, and
    /// dispatch through the registered broker.
    pub async fn route(&self, intent: &OrderIntent) -> Result<OrderResponse, AggregatorError> {
        let entry = self
            .0
            .symbol_map
            .lookup(&intent.asset)
            .ok_or_else(|| AggregatorError::UnknownAsset(intent.asset.clone()))?;
        let routing = self.0.policy.select(entry, intent.venue_hint)?;
        let venue = routing.venue;
        let broker = self
            .0
            .brokers
            .get(&venue)
            .ok_or(AggregatorError::NoBroker(venue))?;

        let ref_price = (self.0.ref_price)(&intent.asset);

        let limit_price = intent
            .limit
            .or(ref_price)
            .ok_or_else(|| AggregatorError::MissingRefPrice(intent.asset.clone()))?;

        let base_qty = match &intent.size {
            SizeSpec::BaseQty { value } => *value,
            SizeSpec::NotionalUsd { value } => {
                let price = ref_price
                    .ok_or_else(|| AggregatorError::MissingRefPrice(intent.asset.clone()))?;
                if price.is_zero() {
                    return Err(AggregatorError::SizeConversion("ref price is zero".into()));
                }
                value / price
            }
            SizeSpec::PctPortfolio { .. } => {
                return Err(AggregatorError::SizeConversion(
                    "PctPortfolio must be resolved by caller before routing".into(),
                ));
            }
        };

        let order_type = match intent.time_in_force {
            Tif::Gtc => ExecOrderType::Gtc,
            Tif::Gtd => ExecOrderType::Gtd,
            Tif::Fok => ExecOrderType::Fok,
            Tif::Fak | Tif::Ioc => ExecOrderType::Fak,
        };

        let request = OrderRequest {
            token_id: routing.symbol.clone(),
            side: intent.side,
            price: limit_price,
            size: base_qty,
            order_type,
            expiration: None,
            post_only: false,
        };

        broker.place_order(request).await.map_err(Into::into)
    }
}

fn spawn_rename_loop(
    inner: Arc<AggregatorInner>,
    mut rx: broadcast::Receiver<MarketEvent>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(event) => {
                    let venue = event.venue();
                    let base = event.symbol().base.clone();
                    let asset_name = inner.symbol_map.asset_for(venue, &base).map(str::to_string);
                    let Some(asset_name) = asset_name else {
                        continue;
                    };
                    let universe = match inner.symbol_map.lookup(&asset_name) {
                        Some(e) => e.universe,
                        None => continue,
                    };
                    debug!(asset = %asset_name, venue = %venue, "aggregator forwarding event");
                    let agg = AggregatedEvent::new(asset_name.clone(), universe, venue, event);
                    let per = inner.per_asset.read().await;
                    if let Some(sender) = per.get(&asset_name) {
                        // Send failure means no live receivers — fine.
                        let _ = sender.send(agg);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    warn!(skipped, "aggregator rename loop lagged");
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

/// Build a [`RefPriceFn`] from a static map. Helper for tests.
pub fn static_ref_prices(map: HashMap<String, Decimal>) -> RefPriceFn {
    Arc::new(move |asset| map.get(asset).copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::Universe;
    use crate::symbol_map::{AssetEntry, VenueRouting};
    use async_trait::async_trait;
    use glitch_core::Side;
    use glitch_execution::{error::ExecutionError, OpenOrder};
    use glitch_risk::{IntentKind, SizeSpec};
    use rust_decimal::Decimal;
    use std::str::FromStr;
    use std::sync::Mutex as StdMutex;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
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
                order_id: "rec-1".into(),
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

    fn btc_map() -> SymbolMap {
        SymbolMap::from_entries(vec![AssetEntry {
            name: "BTC".into(),
            universe: Universe::Spot,
            routing: vec![VenueRouting {
                venue: Venue::Binance,
                symbol: "btcusdt".into(),
                match_base: Some("BTC".into()),
                tick_size: None,
                lot_size: None,
                min_qty: None,
            }],
        }])
    }

    fn aggregator_with(brokers: BrokerMap, prices: HashMap<String, Decimal>) -> Aggregator {
        Aggregator::new(
            btc_map(),
            RoutingPolicy::default(),
            brokers,
            static_ref_prices(prices),
            HashMap::new(),
        )
    }

    #[tokio::test]
    async fn route_notional_converts_to_base_qty() {
        let broker = RecordingBroker::new(Venue::Binance);
        let mut brokers: BrokerMap = HashMap::new();
        brokers.insert(Venue::Binance, broker.clone() as Arc<dyn Broker>);
        let mut prices = HashMap::new();
        prices.insert("BTC".into(), d("50000"));

        let agg = aggregator_with(brokers, prices);
        let intent = OrderIntent {
            strategy_id: "t".into(),
            asset: "BTC".into(),
            side: Side::Buy,
            size: SizeSpec::NotionalUsd { value: d("100") },
            leverage: None,
            kind: IntentKind::OpenPosition,
            venue_hint: None,
            limit: Some(d("50000")),
            time_in_force: Tif::Gtc,
        };
        let resp = agg.route(&intent).await.unwrap();
        assert_eq!(resp.order_id, "rec-1");
        let captured = broker.captured();
        assert_eq!(captured.len(), 1);
        let req = &captured[0];
        assert_eq!(req.token_id, "btcusdt");
        assert_eq!(req.side, Side::Buy);
        assert_eq!(req.size, d("0.002"));
        assert_eq!(req.price, d("50000"));
        assert!(matches!(req.order_type, ExecOrderType::Gtc));
    }

    #[tokio::test]
    async fn route_base_qty_passthrough() {
        let broker = RecordingBroker::new(Venue::Binance);
        let mut brokers: BrokerMap = HashMap::new();
        brokers.insert(Venue::Binance, broker.clone() as Arc<dyn Broker>);
        let agg = aggregator_with(brokers, HashMap::new());
        let intent = OrderIntent {
            strategy_id: "t".into(),
            asset: "BTC".into(),
            side: Side::Sell,
            size: SizeSpec::BaseQty { value: d("0.5") },
            leverage: None,
            kind: IntentKind::LimitOrder,
            venue_hint: None,
            limit: Some(d("60000")),
            time_in_force: Tif::Fok,
        };
        agg.route(&intent).await.unwrap();
        let req = broker.captured().pop().unwrap();
        assert_eq!(req.size, d("0.5"));
        assert!(matches!(req.order_type, ExecOrderType::Fok));
    }

    #[tokio::test]
    async fn route_pct_portfolio_rejected_at_aggregator() {
        let broker = RecordingBroker::new(Venue::Binance);
        let mut brokers: BrokerMap = HashMap::new();
        brokers.insert(Venue::Binance, broker.clone() as Arc<dyn Broker>);
        let agg = aggregator_with(brokers, HashMap::new());
        let intent = OrderIntent {
            strategy_id: "t".into(),
            asset: "BTC".into(),
            side: Side::Buy,
            size: SizeSpec::PctPortfolio { value: d("0.05") },
            leverage: None,
            kind: IntentKind::OpenPosition,
            venue_hint: None,
            limit: Some(d("50000")),
            time_in_force: Tif::Gtc,
        };
        let err = agg.route(&intent).await.unwrap_err();
        assert!(matches!(err, AggregatorError::SizeConversion(_)));
    }

    #[tokio::test]
    async fn route_unknown_asset_errors() {
        let agg = aggregator_with(HashMap::new(), HashMap::new());
        let intent = OrderIntent {
            strategy_id: "t".into(),
            asset: "DOGE".into(),
            side: Side::Buy,
            size: SizeSpec::BaseQty { value: d("1") },
            leverage: None,
            kind: IntentKind::OpenPosition,
            venue_hint: None,
            limit: Some(d("0.1")),
            time_in_force: Tif::Gtc,
        };
        let err = agg.route(&intent).await.unwrap_err();
        assert!(matches!(err, AggregatorError::UnknownAsset(_)));
    }

    #[tokio::test]
    async fn route_uses_venue_hint_override() {
        // Add a second routing for BTC on Polymarket.
        let map = SymbolMap::from_entries(vec![AssetEntry {
            name: "BTC".into(),
            universe: Universe::Spot,
            routing: vec![
                VenueRouting {
                    venue: Venue::Binance,
                    symbol: "btcusdt".into(),
                    match_base: Some("BTC".into()),
                    tick_size: None,
                    lot_size: None,
                    min_qty: None,
                },
                VenueRouting {
                    venue: Venue::Polymarket,
                    symbol: "pm-btc".into(),
                    match_base: None,
                    tick_size: None,
                    lot_size: None,
                    min_qty: None,
                },
            ],
        }]);
        let binance_broker = RecordingBroker::new(Venue::Binance);
        let poly_broker = RecordingBroker::new(Venue::Polymarket);
        let mut brokers: BrokerMap = HashMap::new();
        brokers.insert(Venue::Binance, binance_broker.clone() as Arc<dyn Broker>);
        brokers.insert(Venue::Polymarket, poly_broker.clone() as Arc<dyn Broker>);
        let agg = Aggregator::new(
            map,
            RoutingPolicy::default(),
            brokers,
            static_ref_prices(HashMap::new()),
            HashMap::new(),
        );
        let intent = OrderIntent {
            strategy_id: "t".into(),
            asset: "BTC".into(),
            side: Side::Buy,
            size: SizeSpec::BaseQty { value: d("1") },
            leverage: None,
            kind: IntentKind::OpenPosition,
            venue_hint: Some(Venue::Polymarket),
            limit: Some(d("0.5")),
            time_in_force: Tif::Gtc,
        };
        agg.route(&intent).await.unwrap();
        assert_eq!(poly_broker.captured().len(), 1);
        assert_eq!(binance_broker.captured().len(), 0);
        assert_eq!(poly_broker.captured()[0].token_id, "pm-btc");
    }
}
