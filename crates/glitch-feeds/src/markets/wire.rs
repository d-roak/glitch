//! Decoders for full snapshots and trades, with socket metadata supplied separately
//! for feeds whose messages have no instrument or timestamp. Mock fixtures exercise
//! these same decoders. This module does not open a connection.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Book, Level, MINUTE, Side, Trade, Venue, decimal, freshness, text};
use crate::{Result, coverage};

#[derive(Deserialize)]
struct Message<T> {
    channel: String,
    data: T,
}

#[derive(Deserialize)]
struct HlLevel {
    px: String,
    sz: String,
    n: u32,
}

#[derive(Deserialize)]
struct HlBook {
    coin: String,
    time: i64,
    levels: [Vec<HlLevel>; 2],
}

#[derive(Deserialize)]
struct BinanceBook {
    #[serde(rename = "lastUpdateId")]
    last_update_id: i64,
    bids: Vec<(String, String)>,
    asks: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct CoinbaseBook {
    #[serde(rename = "type")]
    kind: String,
    product_id: String,
    bids: Vec<(String, String)>,
    asks: Vec<(String, String)>,
}

fn levels(rows: Vec<(String, String)>) -> Result<Vec<Level>> {
    rows.into_iter()
        .map(|(price, size)| Level::parse(&price, &size))
        .collect()
}

fn decode_book(venue: Venue, raw: Value, received_at: i64) -> Result<Book> {
    match venue {
        Venue::Hyperliquid => {
            let frame: Message<HlBook> = serde_json::from_value(raw)?;
            if frame.channel != "l2Book" || frame.data.coin != venue.symbol() {
                return Err("unexpected Hyperliquid book channel or symbol".into());
            }
            let parse = |rows: Vec<HlLevel>| -> Result<Vec<Level>> {
                rows.into_iter()
                    .map(|level| {
                        if level.n == 0 {
                            return Err("empty Hyperliquid book level".into());
                        }
                        Level::parse(&level.px, &level.sz)
                    })
                    .collect()
            };
            let [bids, asks] = frame.data.levels;
            Book::new(frame.data.time, "exchange", parse(bids)?, parse(asks)?)
        }
        Venue::Binance => {
            // The symbol comes from the stream subscription and there is no exchange time.
            let frame: BinanceBook = serde_json::from_value(raw)?;
            if frame.last_update_id < 0 {
                return Err("invalid Binance update id".into());
            }
            Book::new(
                received_at,
                "receipt",
                levels(frame.bids)?,
                levels(frame.asks)?,
            )
        }
        Venue::Coinbase => {
            let frame: CoinbaseBook = serde_json::from_value(raw)?;
            if frame.kind != "snapshot" || frame.product_id != venue.symbol() {
                return Err("unexpected Coinbase book type or product".into());
            }
            Book::new(
                received_at,
                "receipt",
                levels(frame.bids)?,
                levels(frame.asks)?,
            )
        }
    }
}

fn center(venue: Venue, time: i64) -> i64 {
    let displacement = match venue {
        Venue::Hyperliquid => -3,
        Venue::Binance => 2,
        Venue::Coinbase => 0,
    };
    let phase = time / MINUTE % 40;
    64_000 + (20 - (phase - 20).abs()) * 4 + displacement
}

pub(super) fn book(venue: Venue, time: i64) -> Result<Book> {
    let mid = center(venue, time);
    let width = match venue {
        Venue::Hyperliquid => 1,
        Venue::Binance => 2,
        Venue::Coinbase => 3,
    };
    let side = |direction: i64| {
        (0..5)
            .map(|index| {
                let price = (mid + direction * (width + index * 2)).to_string();
                let size = format!("{}.{:02}", index / 3, 25 + index * 10);
                match venue {
                    Venue::Hyperliquid => json!({"px": price, "sz": size, "n": index + 1}),
                    _ => json!([price, size]),
                }
            })
            .collect::<Vec<_>>()
    };
    let (bids, asks) = (side(-1_i64), side(1_i64));
    let payload = match venue {
        Venue::Hyperliquid => json!({
            "channel": "l2Book", "data": {"coin": venue.symbol(), "time": time, "levels": [bids, asks]},
        }),
        Venue::Binance => json!({"lastUpdateId": time / MINUTE, "bids": bids, "asks": asks}),
        Venue::Coinbase => {
            json!({"type": "snapshot", "product_id": venue.symbol(), "bids": bids, "asks": asks})
        }
    };
    decode_book(venue, payload, time)
}

#[derive(Deserialize)]
struct HlTrade {
    coin: String,
    tid: i64,
    time: i64,
    side: String,
    px: String,
    sz: String,
}

#[derive(Deserialize)]
struct BinanceTrade {
    #[serde(rename = "e")]
    event: String,
    #[serde(rename = "s")]
    symbol: String,
    #[serde(rename = "t")]
    id: i64,
    #[serde(rename = "T")]
    time: i64,
    #[serde(rename = "m")]
    buyer_is_maker: bool,
    #[serde(rename = "p")]
    price: String,
    #[serde(rename = "q")]
    size: String,
}

#[derive(Deserialize)]
struct CoinbaseMatch {
    #[serde(rename = "type")]
    kind: String,
    product_id: String,
    trade_id: i64,
    time: String,
    side: String,
    price: String,
    size: String,
}

fn decode_trade(venue: Venue, raw: Value) -> Result<Trade> {
    let (id, source_time_ms, side, price, size) = match venue {
        Venue::Hyperliquid => {
            let mut frame: Message<Vec<HlTrade>> = serde_json::from_value(raw)?;
            if frame.channel != "trades" || frame.data.len() != 1 {
                return Err("expected one Hyperliquid trade".into());
            }
            let row = frame.data.pop().ok_or("missing Hyperliquid trade")?;
            if row.coin != venue.symbol() {
                return Err("unexpected Hyperliquid trade symbol".into());
            }
            let side = match row.side.as_str() {
                "B" => Side::Buy,
                "A" => Side::Sell,
                _ => return Err("invalid Hyperliquid trade side".into()),
            };
            (row.tid, row.time, side, row.px, row.sz)
        }
        Venue::Binance => {
            let row: BinanceTrade = serde_json::from_value(raw)?;
            if row.event != "trade" || row.symbol != venue.symbol() {
                return Err("unexpected Binance trade event or symbol".into());
            }
            let side = if row.buyer_is_maker {
                Side::Sell
            } else {
                Side::Buy
            };
            (row.id, row.time, side, row.price, row.size)
        }
        Venue::Coinbase => {
            let row: CoinbaseMatch = serde_json::from_value(raw)?;
            if row.kind != "match" || row.product_id != venue.symbol() {
                return Err("unexpected Coinbase match type or product".into());
            }
            let side = match row.side.as_str() {
                "buy" => Side::Sell,
                "sell" => Side::Buy,
                _ => return Err("invalid Coinbase maker side".into()),
            };
            (
                row.trade_id,
                coinbase_time(&row.time)?,
                side,
                row.price,
                row.size,
            )
        }
    };
    if id < 0 || source_time_ms < 0 {
        return Err("invalid trade id or time".into());
    }
    Ok(Trade {
        id,
        source_time_ms,
        side,
        level: Level::parse(&price, &size)?,
    })
}

fn coinbase_time(input: &str) -> Result<i64> {
    let (day, time) = input
        .strip_suffix('Z')
        .and_then(|value| value.split_once('T'))
        .ok_or("invalid Coinbase UTC time")?;
    let (time, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let parts: Vec<_> = time.split(':').collect();
    let [hour, minute, second] = parts.as_slice() else {
        return Err("invalid Coinbase UTC clock".into());
    };
    let clock = |value: &str, max| -> Result<i64> {
        if value.len() != 2 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("invalid Coinbase UTC clock".into());
        }
        let value = value.parse::<i64>()?;
        if value > max {
            return Err("Coinbase UTC clock out of range".into());
        }
        Ok(value)
    };
    if !(1..=9).contains(&fraction.len()) || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("invalid Coinbase UTC fraction".into());
    }
    let ms = fraction
        .bytes()
        .chain([b'0'; 3])
        .take(3)
        .fold(0_i64, |total, digit| total * 10 + i64::from(digit - b'0'));
    Ok(coverage::date(day)? * MINUTE
        + clock(hour, 23)? * 60 * MINUTE
        + clock(minute, 59)? * MINUTE
        + clock(second, 59)? * 1000
        + ms)
}

pub(super) fn trade(venue: Venue, time: i64) -> Result<Trade> {
    let id = time / MINUTE;
    let buy = id % 2 == 0;
    let price = (center(venue, time) + if buy { 1 } else { -1 }).to_string();
    let size = format!("0.{:02}", 10 + id % 10);
    let payload = match venue {
        Venue::Hyperliquid => json!({"channel": "trades", "data": [{
            "coin": venue.symbol(), "side": if buy { "B" } else { "A" },
            "px": price, "sz": size, "time": time, "tid": id,
            "hash": format!("0x{id:064x}"),
            "users": [format!("0x{:040x}", 1), format!("0x{:040x}", 2)],
        }]}),
        Venue::Binance => json!({
            "e": "trade", "E": time, "s": venue.symbol(), "t": id,
            "p": price, "q": size, "T": time, "m": !buy, "M": true,
        }),
        Venue::Coinbase => {
            let date = coverage::date_label(id)?;
            let hour = id / 60 % 24;
            let minute = id % 60;
            json!({
                "type": "match", "product_id": venue.symbol(), "sequence": id,
                "trade_id": id, "time": format!("{date}T{hour:02}:{minute:02}:00.000Z"),
                "maker_order_id": "00000000-0000-0000-0000-000000000001",
                "taker_order_id": "00000000-0000-0000-0000-000000000002",
                "side": if buy { "sell" } else { "buy" }, "price": price, "size": size,
            })
        }
    };
    decode_trade(venue, payload)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HyperliquidContext {
    mark_px: Option<String>,
    oracle_px: Option<String>,
    funding: Option<String>,
    open_interest: Option<String>,
    day_ntl_vlm: Option<String>,
}

#[derive(Deserialize)]
struct HyperliquidAsset {
    coin: String,
    ctx: HyperliquidContext,
}

#[derive(Deserialize)]
struct BinanceTicker {
    symbol: String,
    #[serde(rename = "closeTime")]
    close_time: i64,
    #[serde(rename = "quoteVolume")]
    quote_volume: Option<String>,
}

#[derive(Deserialize)]
struct CoinbaseStats {
    volume: Option<String>,
}

pub(super) fn stats(venue: Venue, time: i64, now: i64) -> Result<Value> {
    let unsupported = json!({"status": "not_supported"});
    let observed = |raw: Option<String>, unit, time, time_basis| -> Result<Value> {
        let Some(raw) = raw else {
            return Ok(
                json!({"status": "missing", "source_time_ms": time, "time_basis": time_basis}),
            );
        };
        let value = decimal(&raw).ok_or("invalid market stat")?;
        Ok(json!({
            "status": freshness(time, now), "source_time_ms": time, "time_basis": time_basis,
            "value": text(value), "unit": unit,
        }))
    };
    let (mark, oracle, funding, open_interest, volume, countdown) = match venue {
        Venue::Hyperliquid => {
            let mark = center(venue, time).to_string();
            let frame: Message<HyperliquidAsset> = serde_json::from_value(json!({
                "channel": "activeAssetCtx",
                "data": {"coin": venue.symbol(), "ctx": {
                    "markPx": mark, "oraclePx": (center(venue, time) - 2).to_string(),
                    "funding": "0.0000125", "openInterest": "1234.5", "dayNtlVlm": "56800000",
                    "prevDayPx": "64100", "midPx": mark,
                }},
            }))?;
            if frame.channel != "activeAssetCtx" || frame.data.coin != venue.symbol() {
                return Err("unexpected Hyperliquid asset context".into());
            }
            let ctx = frame.data.ctx;
            let interval = 60 * MINUTE;
            let next = now / interval * interval + interval;
            (
                observed(ctx.mark_px, "USD", time, "receipt")?,
                observed(ctx.oracle_px, "USD", time, "receipt")?,
                observed(ctx.funding, "fraction_per_hour", time, "receipt")?,
                observed(ctx.open_interest, "BTC", time, "receipt")?,
                observed(ctx.day_ntl_vlm, "USD", time, "receipt")?,
                json!({"status": "ok", "source_time_ms": now, "time_basis": "mock_schedule",
                    "value": (next - now).to_string(), "unit": "ms", "next_funding_time_ms": next}),
            )
        }
        _ => {
            let volume = match venue {
                Venue::Binance => {
                    let ticker: BinanceTicker = serde_json::from_value(json!({
                        "symbol": venue.symbol(), "closeTime": time, "quoteVolume": "48700000",
                    }))?;
                    if ticker.symbol != venue.symbol() || ticker.close_time < 0 {
                        return Err("unexpected Binance ticker".into());
                    }
                    observed(ticker.quote_volume, "USDC", ticker.close_time, "exchange")?
                }
                Venue::Coinbase => {
                    let stats: CoinbaseStats = serde_json::from_value(json!({
                        "open": "64100", "high": "64200", "low": "63900", "last": "64000",
                        "volume": "721.1", "volume_30day": "22100",
                    }))?;
                    observed(stats.volume, "BTC", time, "receipt")?
                }
                Venue::Hyperliquid => return Err("expected spot stats".into()),
            };
            (
                unsupported.clone(),
                unsupported.clone(),
                unsupported.clone(),
                unsupported.clone(),
                volume,
                unsupported,
            )
        }
    };
    Ok(json!({
        "mark": mark, "oracle": oracle, "funding": funding, "open_interest": open_interest,
        "volume_24h": volume, "funding_countdown": countdown,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_malformed_snapshots_and_crossed_books() {
        for payload in [
            json!({"lastUpdateId": 1, "bids": [["10","0"]], "asks": [["11","1"]]}),
            json!({"lastUpdateId": 1, "bids": [["10","1"]], "asks": [["10","1"]]}),
            json!({"lastUpdateId": 1, "bids": [["10","1"], ["11","1"]], "asks": [["12","1"]]}),
        ] {
            assert!(decode_book(Venue::Binance, payload, 0).is_err());
        }
        let wrong_product =
            json!({"type": "snapshot", "product_id": "ETH-USD", "bids": [], "asks": []});
        assert!(decode_book(Venue::Coinbase, wrong_product, 0).is_err());
    }

    #[test]
    fn normalizes_maker_side_to_aggressor_and_keeps_source_time() -> Result<()> {
        for venue in super::super::VENUES {
            let buy = trade(venue, 2 * MINUTE)?;
            let sell = trade(venue, 3 * MINUTE)?;
            assert!(matches!(buy.side, Side::Buy));
            assert!(matches!(sell.side, Side::Sell));
            assert_eq!(sell.source_time_ms, 3 * MINUTE);
        }
        assert_eq!(coinbase_time("1970-01-02T00:01:02.345678Z")?, 86_462_345);
        assert!(coinbase_time("2026-02-29T00:00:00Z").is_err());
        assert!(coinbase_time("2026-12-08T24:00:00Z").is_err());
        Ok(())
    }
}
