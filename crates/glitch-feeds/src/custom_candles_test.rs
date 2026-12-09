use serde_json::json;

use super::*;

#[test]
fn rest_parser_checks_identity_order_alignment_and_candle_values() -> Result<()> {
    let format = WireFormat::Rest;
    let (start, end) = (0, 120);
    let valid: Value = serde_json::from_slice(&format.payload("ETH/USD", 60, start, end)?)?;
    assert_eq!(
        format
            .rows(&serde_json::to_vec(&valid)?, "ETH/USD", 60, start, end)?
            .len(),
        2
    );
    for (pointer, replacement) in [
        ("/symbol", json!("BTC/USD")),
        ("/interval_minutes", json!(1440)),
        ("/candles/0/start_ms", json!(1)),
        ("/candles/1/start_ms", json!(0)),
        ("/candles/1/start_ms", json!(end * MINUTE_MS)),
        ("/candles/0/high", json!("199")),
        ("/candles/0/volume", json!("-1")),
        ("/candles/0/close", json!(201)),
    ] {
        let mut invalid = valid.clone();
        *invalid
            .pointer_mut(pointer)
            .ok_or("missing fixture field")? = replacement;
        assert!(
            format
                .rows(&serde_json::to_vec(&invalid)?, "ETH/USD", 60, start, end)
                .is_err(),
            "accepted invalid {pointer}"
        );
    }
    Ok(())
}

#[test]
fn uniswap_pool_days_are_bound_to_the_requested_pool_and_window() -> Result<()> {
    let pool = "0x0000000000000000000000000000000000001234";
    let request = pool_request(pool, 1440, 2880);
    assert_eq!(
        request.get("variables"),
        Some(&json!({"pool": pool, "start": 86400, "end": 172800}))
    );
    let fixture = br#"{"data":{"poolDayDatas":[{"date":86400,"pool":{"id":"0x0000000000000000000000000000000000001234"},"open":"1.01","high":"1.30","low":"1.00","close":"1.25","volumeUSD":"10.2501"}]}}"#;
    let rows = WireFormat::Uniswap.rows(fixture, pool, DAY, 1440, 2880)?;
    assert_eq!(
        rows.first().and_then(|row| row.volume_usd.as_deref()),
        Some("10.2501")
    );
    assert!(
        WireFormat::Uniswap
            .rows(fixture, "other", DAY, 1440, 2880)
            .is_err()
    );
    assert!(
        WireFormat::Uniswap
            .rows(fixture, pool, DAY, 0, 1440)
            .is_err()
    );
    assert!(
        WireFormat::Uniswap
            .rows(
                br#"{"data":{"poolDayDatas":[]},"errors":[{"message":"indexing error"}]}"#,
                pool,
                DAY,
                1440,
                2880
            )
            .is_err()
    );
    Ok(())
}
