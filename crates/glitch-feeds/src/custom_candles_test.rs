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
