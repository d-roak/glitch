use super::*;

const HOUR_MS: i64 = 3_600_000;

fn candle(start_ms: i64, high: &str, close: &str, volume: &str) -> Candle {
    Candle {
        start_ms,
        end_ms: 0,
        open: "100".into(),
        high: high.into(),
        low: "99".into(),
        close: close.into(),
        volume: volume.into(),
    }
}

fn check(rows: Vec<Candle>) -> Result<Vec<Candle>> {
    validate(rows, 0, 2 * HOUR_MS, HOUR_MS)
}

#[test]
fn validation_checks_order_alignment_window_and_candle_values() -> Result<()> {
    let rows = check(vec![
        candle(0, "102", "101", "50"),
        candle(HOUR_MS, "102", "101", "0"),
    ])?;
    assert_eq!(
        rows.iter().map(|row| row.end_ms).collect::<Vec<_>>(),
        [HOUR_MS, 2 * HOUR_MS]
    );
    for invalid in [
        vec![candle(1, "102", "101", "50")],
        vec![
            candle(HOUR_MS, "102", "101", "50"),
            candle(0, "102", "101", "50"),
        ],
        vec![candle(2 * HOUR_MS, "102", "101", "50")],
        vec![candle(0, "99.5", "101", "50")],
        vec![candle(0, "102", "101", "-1")],
        vec![candle(0, "102", "103", "50")],
    ] {
        assert!(check(invalid).is_err());
    }
    Ok(())
}
