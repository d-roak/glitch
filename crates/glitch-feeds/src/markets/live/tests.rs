#![allow(clippy::indexing_slicing)]

use super::*;

const START: i64 = 1_735_689_600_000;

fn fixture() -> Value {
    json!({
        "sequence": 900, "time": "2025-01-01T00:00:00.123456Z", "auction_mode": false,
        "bids": [["98", "3", 1], ["99", "2", 4]],
        "asks": [["103", "3", 1], ["101", "1", 1]],
    })
}

fn observation(value: &Value, received: i64) -> Result<Observation> {
    Observation::parse(&serde_json::to_vec(value)?, received)
}

fn assert_decimal(value: &Value, expected: &str) -> Result<()> {
    let actual = value.as_str().ok_or("expected decimal JSON string")?;
    assert_eq!(
        Dec::parse(actual)?.compare(&Dec::parse(expected)?),
        Ordering::Equal
    );
    Ok(())
}

#[test]
fn normalizes_aggregates_and_rejects_bad_snapshots() -> Result<()> {
    let valid = observation(&fixture(), START + 1_000)?;
    assert_eq!(valid.book.source_time_ms, START + 123);
    assert_eq!(valid.book.view(START + 1_000)?["bids"][0]["size"], "2");
    assert_decimal(&valid.book.view(START + 1_000)?["mid"], "100")?;
    for (field, invalid) in [
        ("time", json!("2025-02-29T00:00:00Z")),
        ("time", json!("2025-01-01T00:00:02Z")),
        ("time", json!("2025-01-01T00:00:00.Z")),
        ("auction_mode", json!(true)),
        ("bids", json!([["99", "2", 0]])),
        ("bids", json!([["99", "2", 1], ["99.0", "1", 1]])),
        ("bids", json!([["101", "2", 1]])),
        ("asks", json!([])),
    ] {
        let mut value = fixture();
        value[field] = invalid;
        assert!(observation(&value, START + 1_000).is_err(), "{field}");
    }
    Ok(())
}

#[test]
fn routes_use_retained_books_and_keep_quote_gaps() -> Result<()> {
    let market = LiveMarkets::new(parse_fee("10")?);
    let path = "/api/markets/BTC-USD/venues/coinbase/book";
    assert_eq!(market.route(path, "", START)?.1["status"], "missing");
    assert_eq!(market.route("/api/markets", "", START)?.1["mock"], false);
    market
        .history
        .write()
        .map_err(|_| "test history lock")?
        .record(observation(&fixture(), START + 1_000)?)?;

    let now = START + 2_000;
    let quote_path = "/api/markets/BTC-USD/quotes";
    let (_, quotes) = market.route(quote_path, "size=2&window=5m", now)?;
    assert_decimal(&quotes["reference_mid"]["price"], "100")?;
    assert_eq!(quotes["venues"][0]["fee"]["bps"], "10");
    let point = &quotes["venues"][0]["points"][4];
    assert_decimal(&point["ask"]["gross_price"], "102")?;
    assert_decimal(&point["ask"]["price"], "102.102")?;
    assert_decimal(&point["bid"]["price"], "98.901")?;
    assert_eq!(point["sample_time_ms"], START + 1_000);
    assert_eq!(quotes["ranking"][0]["venue"], ID);
    let (_, large) = market.route(quote_path, "size=10&window=5m", now)?;
    assert_eq!(
        large["venues"][0]["points"][4]["ask"]["status"],
        "insufficient_depth"
    );
    assert!(
        large["venues"][0]["points"][4]["ask"]
            .get("price")
            .is_none()
    );
    let (_, gap) = market.route(quote_path, "size=2&window=5m", now + MINUTE)?;
    assert_eq!(gap["venues"][0]["points"][4]["bid"]["status"], "missing");
    assert_eq!(gap["ranking"], json!([]));
    let (_, depth) = market.route("/api/markets/BTC-USD/depth", "", now)?;
    assert_decimal(&depth["venues"][0]["asks"][1]["offset_bps"], "300")?;
    assert_decimal(&depth["venues"][0]["asks"][1]["cumulative_size"], "4")?;
    assert_eq!(
        market.route(path, "", now + 3 * MINUTE)?.1["status"],
        "stale"
    );
    assert_eq!(
        market.route(path, "", now + RETENTION)?.1["status"],
        "missing"
    );
    assert_eq!(market.route(quote_path, "size=0&window=5m", now)?.0, 400);
    assert_eq!(market.route("/api/markets/ETH-USDC/depth", "", now)?.0, 404);
    assert_eq!(
        market
            .route(
                "/api/markets/BTC-USD/venues/coinbase/candles",
                "interval=1h",
                now
            )?
            .1["status"],
        "missing"
    );
    Ok(())
}

#[test]
fn retention_caps_snapshots_and_rejects_regressions() -> Result<()> {
    let mut history = History::default();
    for minute in 0..=1_440 {
        let received = START + minute * MINUTE;
        let mut item = observation(&fixture(), received + 1_000)?;
        item.book.source_time_ms = received;
        item.sequence += u64::try_from(minute)?;
        history.record(item)?;
    }
    assert_eq!(history.0.len(), 1_440);
    assert_eq!(
        history.0.first_key_value().map(|(time, _)| *time),
        Some(START + MINUTE)
    );
    assert!(
        history
            .record(observation(&fixture(), START + RETENTION + MINUTE)?)
            .is_err()
    );
    Ok(())
}

#[test]
fn candle_route_aggregates_contiguous_buckets_and_preserves_gaps() -> Result<()> {
    use glitch_collect::coinbase::PageResponse;

    let start = u64::try_from(START)? / 1000;
    let end = START + 30 * MINUTE;
    assert_eq!(
        poll_window(end + 9_999).ok_or("no window")?.end,
        start + 1500
    );
    let received = end + 10_000;
    let window = poll_window(received).ok_or("no window")?;
    assert_eq!(window.end - window.start, 86_400);
    let wire = json!([
        [start + 1800, 99, 110, 100, 105, 50],
        [start + 1500, 98, 109, 101, 105, 4],
        [start + 900, 99, 110, 100, 101, 3],
        [start + 600, 97, 103, 99, 102, 0.3],
        [start + 300, 98, 104, 100, 99, 0.2],
        [start, 99, 103, 101, 100, 0.1],
    ]);
    let market = LiveMarkets::new(parse_fee("10")?);
    let parse = |value: &Value| {
        CandlePage::parse(
            window,
            PageResponse {
                received_ms: u64::try_from(received)?,
                round_trip_ms: 10,
                bytes: serde_json::to_vec(value)?,
            },
        )
    };
    assert!(parse(&json!([[start, 104, 103, 101, 100, 1]])).is_err());
    assert!(parse(&json!([wire[5], wire[5]])).is_err());
    *market.candles.write().map_err(|_| "test candle lock")? = Some(Arc::new(parse(&wire)?));

    let path = "/api/markets/BTC-USD/venues/coinbase/candles";
    assert_eq!(market.route(path, "interval=1m", received)?.0, 400);
    assert_eq!(
        market.route(path, "interval=15m", received - 1)?.1["status"],
        "missing"
    );
    let (_, view) = market.route(path, "interval=15m", received)?;
    assert_eq!(view["mock"], false);
    assert_eq!(view["time_basis"], "bucket_end");
    assert_eq!(view["source_time_ms"], START + 15 * MINUTE);
    assert_eq!(view["received_at_ms"], received);
    let rows = view["candles"].as_array().ok_or("missing rows")?;
    let [first, gap] = rows.last_chunk::<2>().ok_or("missing test buckets")?;
    assert_eq!(first["start_ms"], START);
    for (field, expected) in [
        ("open", "101"),
        ("high", "104"),
        ("low", "97"),
        ("close", "102"),
        ("volume", "0.6"),
    ] {
        assert_decimal(&first[field], expected)?;
    }
    assert_eq!(gap["start_ms"], START + 15 * MINUTE);
    assert_eq!(gap["status"], "missing");
    assert!(gap.get("volume").is_none());
    let (_, native) = market.route(path, "interval=5m", received)?;
    assert_eq!(native["source_time_ms"], end);
    assert_eq!(
        market.route(path, "interval=15m", received + 5 * MINUTE)?.1["status"],
        "stale"
    );
    assert_eq!(
        market.route(path, "interval=15m", received + RETENTION)?.1["status"],
        "missing"
    );
    Ok(())
}
