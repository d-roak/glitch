pub mod cron_metrics;
pub mod history;
pub mod quality;
pub mod rest;
pub mod types;

use std::time::Duration;

use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use glitch_core::{MarketEvent, Quote, Symbol, TradeUpdate, Venue};
use glitch_data_core::error::DataError;
use glitch_data_core::exchange::{ConnectorConfig, Exchange};
use glitch_data_core::util;
use rust_decimal::Decimal;
use serde::Deserialize;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tracing::{error, info, warn};

pub struct Polymarket;

impl Exchange for Polymarket {
    fn name(&self) -> &str {
        "polymarket"
    }

    fn start(
        &self,
        config: ConnectorConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>> {
        tokio::spawn(run_polymarket(config, tx))
    }
}

const WS_URL: &str = "wss://ws-subscriptions-clob.polymarket.com/ws/market";
const PING_INTERVAL: Duration = Duration::from_secs(10);

async fn run_polymarket(
    config: ConnectorConfig,
    tx: broadcast::Sender<MarketEvent>,
) -> Result<(), DataError> {
    let mut backoff = util::INITIAL_BACKOFF;
    let mut retries = 0u32;

    loop {
        info!(url = WS_URL, "connecting to Polymarket");

        let ws = match tokio_tungstenite::connect_async(WS_URL).await {
            Ok((ws, _)) => {
                info!("connected to Polymarket");
                backoff = util::INITIAL_BACKOFF;
                retries = 0;
                ws
            }
            Err(e) => {
                retries += 1;
                if retries > util::MAX_RETRIES {
                    return Err(DataError::MaxReconnects(util::MAX_RETRIES));
                }
                warn!(err = %e, retry = retries, "connection failed, retrying");
                tokio::time::sleep(backoff).await;
                backoff = util::next_backoff(backoff);
                continue;
            }
        };

        let (mut write, mut read) = ws.split();

        let subscribe = serde_json::json!({
            "assets_ids": config.symbols,
            "type": "market",
            "custom_feature_enabled": true
        });
        if let Err(e) = write
            .send(Message::Text(subscribe.to_string().into()))
            .await
        {
            warn!(err = %e, "failed to send subscribe");
            retries += 1;
            if retries > util::MAX_RETRIES {
                return Err(DataError::MaxReconnects(util::MAX_RETRIES));
            }
            tokio::time::sleep(backoff).await;
            backoff = util::next_backoff(backoff);
            continue;
        }

        let mut ping_interval = tokio::time::interval(PING_INTERVAL);
        ping_interval.tick().await; // consume immediate first tick

        loop {
            tokio::select! {
                msg = read.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            if AsRef::<str>::as_ref(&text) == "PONG" {
                                continue;
                            }
                            match parse_polymarket_msg(&text) {
                                Ok(events) => {
                                    for event in events {
                                        let _ = tx.send(event);
                                    }
                                }
                                Err(e) => {
                                    warn!(err = %e, "failed to parse polymarket message");
                                }
                            }
                        }
                        Some(Ok(Message::Ping(data))) => {
                            if let Err(e) = write.send(Message::Pong(data)).await {
                                warn!(err = %e, "failed to send pong");
                                break;
                            }
                        }
                        Some(Ok(Message::Close(_))) => {
                            info!("Polymarket connection closed");
                            break;
                        }
                        Some(Err(e)) => {
                            error!(err = %e, "websocket error");
                            break;
                        }
                        None => {
                            info!("Polymarket stream ended");
                            break;
                        }
                        _ => {}
                    }
                }
                _ = ping_interval.tick() => {
                    if let Err(e) = write.send(Message::Text("PING".into())).await {
                        warn!(err = %e, "failed to send PING");
                        break;
                    }
                }
            }
        }

        retries += 1;
        if retries > util::MAX_RETRIES {
            return Err(DataError::MaxReconnects(util::MAX_RETRIES));
        }
        warn!(retry = retries, backoff_ms = backoff.as_millis(), "reconnecting to Polymarket");
        tokio::time::sleep(backoff).await;
        backoff = util::next_backoff(backoff);
    }
}

#[derive(Debug, Deserialize)]
struct WsEvent {
    #[serde(default)]
    event_type: String,
    #[serde(default)]
    asset_id: String,
    // book events
    #[serde(default)]
    bids: Option<Vec<WsLevel>>,
    #[serde(default)]
    asks: Option<Vec<WsLevel>>,
    // price_change events
    #[serde(default)]
    price_changes: Option<Vec<WsPriceChange>>,
    // last_trade_price events
    #[serde(default)]
    price: Option<String>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    side: Option<String>,
    // tick_size_change events
    #[serde(default)]
    old_tick_size: Option<String>,
    #[serde(default)]
    new_tick_size: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WsLevel {
    price: String,
    size: String,
}

#[derive(Debug, Deserialize)]
struct WsPriceChange {
    asset_id: String,
    #[serde(default)]
    best_bid: Option<String>,
    #[serde(default)]
    best_ask: Option<String>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    side: Option<String>,
}

fn parse_decimal(s: &str) -> Option<Decimal> {
    s.parse::<Decimal>().ok()
}

fn parse_polymarket_msg(text: &str) -> Result<Vec<MarketEvent>, DataError> {
    let events: Vec<WsEvent> = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => match serde_json::from_str::<WsEvent>(text) {
            Ok(e) => vec![e],
            Err(e) => return Err(DataError::Json(e)),
        },
    };

    let mut results = Vec::new();

    for event in events {
        match event.event_type.as_str() {
            "book" => {
                let best_bid = event.bids.as_ref().and_then(|b| b.first());
                let best_ask = event.asks.as_ref().and_then(|a| a.first());

                if let (Some(bid), Some(ask)) = (best_bid, best_ask) {
                    if let (Some(bp), Some(bq), Some(ap), Some(aq)) = (
                        parse_decimal(&bid.price),
                        parse_decimal(&bid.size),
                        parse_decimal(&ask.price),
                        parse_decimal(&ask.size),
                    ) {
                        results.push(MarketEvent::QuoteUpdate(Quote {
                            venue: Venue::Polymarket,
                            symbol: Symbol::new(event.asset_id.clone(), "USD"),
                            bid_price: bp,
                            bid_qty: bq,
                            ask_price: ap,
                            ask_qty: aq,
                            timestamp: Utc::now(),
                        }));
                    }
                }
            }
            "price_change" => {
                if let Some(changes) = &event.price_changes {
                    for pc in changes {
                        if let (Some(bid), Some(ask)) =
                            (pc.best_bid.as_deref().and_then(parse_decimal),
                             pc.best_ask.as_deref().and_then(parse_decimal))
                        {
                            let bid_qty = pc.size.as_deref()
                                .and_then(parse_decimal)
                                .unwrap_or(Decimal::ZERO);
                            results.push(MarketEvent::QuoteUpdate(Quote {
                                venue: Venue::Polymarket,
                                symbol: Symbol::new(pc.asset_id.clone(), "USD"),
                                bid_price: bid,
                                bid_qty,
                                ask_price: ask,
                                ask_qty: Decimal::ZERO,
                                timestamp: Utc::now(),
                            }));
                        }
                    }
                }
            }
            "last_trade_price" => {
                if let Some(price) = event.price.as_deref().and_then(parse_decimal) {
                    let qty = event.size.as_deref()
                        .and_then(parse_decimal)
                        .unwrap_or(Decimal::ZERO);
                    let is_buyer_maker = event.side.as_deref() == Some("SELL");
                    results.push(MarketEvent::Trade(TradeUpdate {
                        venue: Venue::Polymarket,
                        symbol: Symbol::new(event.asset_id.clone(), "USD"),
                        price,
                        qty,
                        is_buyer_maker,
                        timestamp: Utc::now(),
                    }));
                }
            }
            "tick_size_change" => {
                warn!(
                    asset_id = %event.asset_id,
                    old = ?event.old_tick_size,
                    new = ?event.new_tick_size,
                    "tick size changed — update orders accordingly"
                );
            }
            _ => {}
        }
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_book_event() {
        let json = r#"[{
            "event_type": "book",
            "asset_id": "123456",
            "market": "0xabc",
            "bids": [{"price": ".48", "size": "30"}],
            "asks": [{"price": ".52", "size": "25"}]
        }]"#;

        let events = parse_polymarket_msg(json).unwrap();
        assert_eq!(events.len(), 1);
        match &events[0] {
            MarketEvent::QuoteUpdate(q) => {
                assert_eq!(q.venue, Venue::Polymarket);
                assert_eq!(q.symbol.base, "123456");
                assert_eq!(q.bid_price, Decimal::new(48, 2));
                assert_eq!(q.ask_price, Decimal::new(52, 2));
                assert_eq!(q.bid_qty, Decimal::new(30, 0));
                assert_eq!(q.ask_qty, Decimal::new(25, 0));
            }
            _ => panic!("expected QuoteUpdate"),
        }
    }

    #[test]
    fn test_parse_price_change_event() {
        let json = r#"[{
            "event_type": "price_change",
            "market": "0xabc",
            "price_changes": [{
                "asset_id": "123456",
                "price": "0.5",
                "size": "200",
                "side": "BUY",
                "best_bid": "0.5",
                "best_ask": "0.55"
            }]
        }]"#;

        let events = parse_polymarket_msg(json).unwrap();
        assert_eq!(events.len(), 1);
        match &events[0] {
            MarketEvent::QuoteUpdate(q) => {
                assert_eq!(q.bid_price, Decimal::new(5, 1));
                assert_eq!(q.ask_price, Decimal::new(55, 2));
            }
            _ => panic!("expected QuoteUpdate"),
        }
    }

    #[test]
    fn test_parse_last_trade_price() {
        let json = r#"{
            "event_type": "last_trade_price",
            "asset_id": "123456",
            "price": "0.57",
            "size": "10",
            "side": "BUY"
        }"#;

        let events = parse_polymarket_msg(json).unwrap();
        assert_eq!(events.len(), 1);
        match &events[0] {
            MarketEvent::Trade(t) => {
                assert_eq!(t.venue, Venue::Polymarket);
                assert_eq!(t.price, Decimal::new(57, 2));
                assert_eq!(t.qty, Decimal::new(10, 0));
                assert!(!t.is_buyer_maker);
            }
            _ => panic!("expected Trade"),
        }
    }

    #[test]
    fn test_parse_tick_size_change() {
        let json = r#"{
            "event_type": "tick_size_change",
            "asset_id": "123456",
            "old_tick_size": "0.01",
            "new_tick_size": "0.001"
        }"#;

        let events = parse_polymarket_msg(json).unwrap();
        assert!(events.is_empty());
    }

    #[test]
    fn test_parse_unknown_event() {
        let json = r#"{"event_type": "new_market", "asset_id": "999"}"#;
        let events = parse_polymarket_msg(json).unwrap();
        assert!(events.is_empty());
    }
}
