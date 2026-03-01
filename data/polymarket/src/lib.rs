use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use glitch_core::{MarketEvent, Quote, Symbol, Venue};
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

        // Subscribe to asset IDs
        let subscribe = serde_json::json!({
            "assets_ids": config.symbols,
            "type": "market"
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

        loop {
            match read.next().await {
                Some(Ok(Message::Text(text))) => {
                    match parse_polymarket_msg(&text, &config.symbols) {
                        Ok(Some(event)) => {
                            let _ = tx.send(event);
                        }
                        Ok(None) => {}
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
struct PolymarketEvent {
    #[serde(default)]
    event_type: String,
    #[serde(default)]
    asset_id: String,
    #[serde(default)]
    price: Option<Decimal>,
    // Book events
    #[serde(default)]
    bids: Option<Vec<PolymarketLevel>>,
    #[serde(default)]
    asks: Option<Vec<PolymarketLevel>>,
}

#[derive(Debug, Deserialize)]
struct PolymarketLevel {
    price: Decimal,
    size: Decimal,
}

fn parse_polymarket_msg(
    text: &str,
    _asset_ids: &[String],
) -> Result<Option<MarketEvent>, DataError> {
    let events: Vec<PolymarketEvent> = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => {
            // Try single event
            match serde_json::from_str::<PolymarketEvent>(text) {
                Ok(e) => vec![e],
                Err(e) => return Err(DataError::Json(e)),
            }
        }
    };

    for event in events {
        match event.event_type.as_str() {
            "book" => {
                let best_bid = event.bids.as_ref().and_then(|b| b.first());
                let best_ask = event.asks.as_ref().and_then(|a| a.first());

                if let (Some(bid), Some(ask)) = (best_bid, best_ask) {
                    return Ok(Some(MarketEvent::QuoteUpdate(Quote {
                        venue: Venue::Polymarket,
                        symbol: Symbol::new(event.asset_id.clone(), "USD"),
                        bid_price: bid.price,
                        bid_qty: bid.size,
                        ask_price: ask.price,
                        ask_qty: ask.size,
                        timestamp: Utc::now(),
                    })));
                }
            }
            "price_change" => {
                if let Some(price) = event.price {
                    return Ok(Some(MarketEvent::QuoteUpdate(Quote {
                        venue: Venue::Polymarket,
                        symbol: Symbol::new(event.asset_id.clone(), "USD"),
                        bid_price: price,
                        bid_qty: Decimal::ZERO,
                        ask_price: price,
                        ask_qty: Decimal::ZERO,
                        timestamp: Utc::now(),
                    })));
                }
            }
            _ => {}
        }
    }

    Ok(None)
}
