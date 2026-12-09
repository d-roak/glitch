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
        "not_supported"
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
