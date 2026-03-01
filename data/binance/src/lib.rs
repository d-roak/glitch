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

pub struct Binance;

impl Exchange for Binance {
    fn name(&self) -> &str {
        "binance"
    }

    fn start(
        &self,
        config: ConnectorConfig,
        tx: broadcast::Sender<MarketEvent>,
    ) -> JoinHandle<Result<(), DataError>> {
        tokio::spawn(run_binance(config, tx))
    }
}

async fn run_binance(
    config: ConnectorConfig,
    tx: broadcast::Sender<MarketEvent>,
) -> Result<(), DataError> {
    let url = build_combined_stream_url(&config.symbols);
    let mut backoff = util::INITIAL_BACKOFF;
    let mut retries = 0u32;

    loop {
        info!(url = %url, "connecting to Binance");

        let ws = match tokio_tungstenite::connect_async(&url).await {
            Ok((ws, _)) => {
                info!("connected to Binance");
                backoff = util::INITIAL_BACKOFF;
                retries = 0;
                ws
            }
            Err(e) => {
                retries += 1;
                if retries > util::MAX_RETRIES {
                    return Err(DataError::MaxReconnects(util::MAX_RETRIES));
                }
                warn!(err = %e, retry = retries, backoff_ms = backoff.as_millis(), "connection failed, retrying");
                tokio::time::sleep(backoff).await;
                backoff = util::next_backoff(backoff);
                continue;
            }
        };

        let (mut write, mut read) = ws.split();

        loop {
            match read.next().await {
                Some(Ok(Message::Text(text))) => {
                    match parse_combined_stream_msg(&text) {
                        Ok(Some(event)) => {
                            let _ = tx.send(event);
                        }
                        Ok(None) => {} // unknown stream, skip
                        Err(e) => {
                            warn!(err = %e, "failed to parse message");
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
                    info!("received close frame");
                    break;
                }
                Some(Err(e)) => {
                    error!(err = %e, "websocket error");
                    break;
                }
                None => {
                    info!("stream ended");
                    break;
                }
                _ => {}
            }
        }

        retries += 1;
        if retries > util::MAX_RETRIES {
            return Err(DataError::MaxReconnects(util::MAX_RETRIES));
        }
        warn!(retry = retries, backoff_ms = backoff.as_millis(), "reconnecting");
        tokio::time::sleep(backoff).await;
        backoff = util::next_backoff(backoff);
    }
}

fn build_combined_stream_url(symbols: &[String]) -> String {
    let streams: Vec<String> = symbols
        .iter()
        .flat_map(|s| {
            let lower = s.to_lowercase();
            vec![format!("{lower}@bookTicker"), format!("{lower}@trade")]
        })
        .collect();

    format!(
        "wss://stream.binance.com:9443/stream?streams={}",
        streams.join("/")
    )
}

pub fn normalize_binance_symbol(raw: &str) -> Symbol {
    let upper = raw.to_uppercase();
    // Try common quote currencies (longest match first)
    for quote in &["USDT", "USDC", "BUSD", "BTC", "ETH", "BNB"] {
        if let Some(base) = upper.strip_suffix(quote) {
            if !base.is_empty() {
                return Symbol::new(base, *quote);
            }
        }
    }
    // Fallback: treat whole string as base with unknown quote
    Symbol::new(upper, "???")
}

#[derive(Debug, Deserialize)]
struct CombinedStreamMsg {
    stream: String,
    data: serde_json::Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BinanceBookTicker {
    #[serde(rename = "s")]
    symbol: String,
    #[serde(rename = "b")]
    bid_price: Decimal,
    #[serde(rename = "B")]
    bid_qty: Decimal,
    #[serde(rename = "a")]
    ask_price: Decimal,
    #[serde(rename = "A")]
    ask_qty: Decimal,
}

#[derive(Debug, Deserialize)]
struct BinanceTrade {
    #[serde(rename = "s")]
    symbol: String,
    #[serde(rename = "p")]
    price: Decimal,
    #[serde(rename = "q")]
    qty: Decimal,
    #[serde(rename = "m")]
    is_buyer_maker: bool,
    #[serde(rename = "T")]
    trade_time: i64,
}

fn parse_combined_stream_msg(text: &str) -> Result<Option<MarketEvent>, DataError> {
    let msg: CombinedStreamMsg = serde_json::from_str(text)?;

    if msg.stream.ends_with("@bookTicker") {
        let ticker: BinanceBookTicker = serde_json::from_value(msg.data)?;
        let symbol = normalize_binance_symbol(&ticker.symbol);
        Ok(Some(MarketEvent::QuoteUpdate(Quote {
            venue: Venue::Binance,
            symbol,
            bid_price: ticker.bid_price,
            bid_qty: ticker.bid_qty,
            ask_price: ticker.ask_price,
            ask_qty: ticker.ask_qty,
            timestamp: Utc::now(),
        })))
    } else if msg.stream.ends_with("@trade") {
        let trade: BinanceTrade = serde_json::from_value(msg.data)?;
        let symbol = normalize_binance_symbol(&trade.symbol);
        let timestamp = chrono::DateTime::from_timestamp_millis(trade.trade_time)
            .unwrap_or_else(Utc::now);
        Ok(Some(MarketEvent::Trade(TradeUpdate {
            venue: Venue::Binance,
            symbol,
            price: trade.price,
            qty: trade.qty,
            is_buyer_maker: trade.is_buyer_maker,
            timestamp,
        })))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_binance_symbol() {
        let s = normalize_binance_symbol("BTCUSDT");
        assert_eq!(s.base, "BTC");
        assert_eq!(s.quote, "USDT");

        let s = normalize_binance_symbol("ETHBTC");
        assert_eq!(s.base, "ETH");
        assert_eq!(s.quote, "BTC");

        let s = normalize_binance_symbol("SOLUSDC");
        assert_eq!(s.base, "SOL");
        assert_eq!(s.quote, "USDC");
    }

    #[test]
    fn test_parse_book_ticker() {
        let json = r#"{
            "stream": "btcusdt@bookTicker",
            "data": {
                "u": 400900217,
                "s": "BTCUSDT",
                "b": "25.35190000",
                "B": "31.21000000",
                "a": "25.36520000",
                "A": "40.66000000"
            }
        }"#;

        let event = parse_combined_stream_msg(json).unwrap().unwrap();
        match event {
            MarketEvent::QuoteUpdate(q) => {
                assert_eq!(q.venue, Venue::Binance);
                assert_eq!(q.symbol.base, "BTC");
                assert_eq!(q.symbol.quote, "USDT");
                assert_eq!(q.bid_price, Decimal::new(2535190000, 8));
                assert_eq!(q.ask_price, Decimal::new(2536520000, 8));
            }
            _ => panic!("expected QuoteUpdate"),
        }
    }

    #[test]
    fn test_parse_trade() {
        let json = r#"{
            "stream": "btcusdt@trade",
            "data": {
                "e": "trade",
                "E": 1672515782136,
                "s": "BTCUSDT",
                "t": 12345,
                "p": "0.001",
                "q": "100",
                "T": 1672515782136,
                "m": true,
                "M": true
            }
        }"#;

        let event = parse_combined_stream_msg(json).unwrap().unwrap();
        match event {
            MarketEvent::Trade(t) => {
                assert_eq!(t.venue, Venue::Binance);
                assert_eq!(t.symbol.base, "BTC");
                assert_eq!(t.symbol.quote, "USDT");
                assert_eq!(t.price, Decimal::new(1, 3));
                assert_eq!(t.qty, Decimal::new(100, 0));
                assert!(t.is_buyer_maker);
            }
            _ => panic!("expected Trade"),
        }
    }

    #[test]
    fn test_unknown_stream_returns_none() {
        let json = r#"{
            "stream": "btcusdt@depth",
            "data": {}
        }"#;

        let result = parse_combined_stream_msg(json).unwrap();
        assert!(result.is_none());
    }
}
