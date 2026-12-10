#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "fixed signal fixtures"
)]

use glitch_exec_hl::btc_signal::{Candle, Direction, Strategy, evaluate};
use glitch_num::Dec;

fn candle(index: i64, open: &str, high: &str, low: &str, close: &str) -> Candle {
    let parse = |value| Dec::parse(value).unwrap();
    Candle {
        start_ms: index * 180_000,
        open: parse(open),
        high: parse(high),
        low: parse(low),
        close: parse(close),
        volume: parse("1"),
        trades: 1,
    }
}

#[test]
fn ema_seeds_with_running_mean_and_compares_across_utc_reset() {
    let candles = [
        candle(477, "9", "9", "9", "9"),
        candle(478, "12", "12", "12", "12"),
        candle(479, "15", "15", "15", "15"),
        candle(480, "6", "6", "6", "6"),
        candle(481, "12", "12", "12", "12"),
    ];
    let signals = evaluate(Strategy::EmaVwap3, &candles).unwrap();
    assert_eq!(
        signals[0]
            .ema_vwap
            .unwrap()
            .ema
            .compare(&Dec::parse("9").unwrap()),
        std::cmp::Ordering::Equal
    );
    assert_eq!(
        signals[1]
            .ema_vwap
            .unwrap()
            .ema
            .compare(&Dec::parse("10.5").unwrap()),
        std::cmp::Ordering::Equal
    );
    assert_eq!(signals[2].entry, Direction::Flat);
    assert_eq!(signals[3].entry, Direction::Long);
    let diagnostics = signals[3].ema_vwap.unwrap();
    assert_eq!(
        diagnostics.ema.compare(&Dec::parse("9").unwrap()),
        std::cmp::Ordering::Equal
    );
    assert_eq!(
        diagnostics.vwap.compare(&Dec::parse("6").unwrap()),
        std::cmp::Ordering::Equal
    );
    assert_eq!(signals[3].target, None);
    assert_eq!(signals[4].entry, Direction::Flat);
}

#[test]
fn momentum_enters_only_on_fresh_nonzero_targets() {
    let candles: Vec<_> = (0..25)
        .map(|index| {
            let close = match index {
                20 | 21 | 23 => "10.00001",
                24 => "9.99999",
                _ => "10",
            };
            candle(index, close, close, close, close)
        })
        .collect();
    let signals = evaluate(Strategy::Momentum20, &candles).unwrap();
    let flat = Direction::Flat;
    let long = Direction::Long;
    let short = Direction::Short;
    assert!(
        signals[..20]
            .iter()
            .all(|s| s.entry == flat && s.target == Some(flat))
    );
    assert_eq!(
        signals[20..]
            .iter()
            .map(|s| (s.entry, s.target.unwrap()))
            .collect::<Vec<_>>(),
        [
            (long, long),
            (flat, long),
            (flat, flat),
            (long, long),
            (short, short)
        ]
    );
}

#[test]
fn both_strategies_reject_invalid_candles_before_evaluating() {
    let bar = candle(0, "10", "11", "9", "10");
    let valid = [
        bar,
        candle(1, "10", "11", "9", "10"),
        candle(2, "10", "11", "9", "10"),
    ];
    let last = valid[2];
    let invalid = [
        Candle {
            start_ms: -180_000,
            ..last
        },
        Candle {
            start_ms: last.start_ms + 1,
            ..last
        },
        Candle {
            start_ms: 180_000,
            ..last
        },
        Candle {
            start_ms: 540_000,
            ..last
        },
        Candle { trades: 0, ..last },
        Candle {
            volume: Dec::parse("0").unwrap(),
            ..last
        },
        Candle {
            open: Dec::parse("12").unwrap(),
            ..last
        },
        Candle {
            close: Dec::parse("8").unwrap(),
            ..last
        },
        Candle {
            low: Dec::parse("0").unwrap(),
            ..last
        },
    ];
    for strategy in [Strategy::EmaVwap3, Strategy::Momentum20] {
        assert!(evaluate(strategy, &valid).is_ok());
        assert!(evaluate(strategy, &valid[..2]).is_err());
        for last in invalid {
            assert!(evaluate(strategy, &[valid[0], valid[1], last]).is_err());
        }
    }
}
