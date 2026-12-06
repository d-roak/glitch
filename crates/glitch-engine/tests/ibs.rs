#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_engine::ibs::{Bar, Day, DayStatus, Error, Leg, Market, Scenario, ibs_v1};
use glitch_num::Dec;

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

fn d(text: &str) -> Dec {
    Dec::parse(text).unwrap()
}

fn assert_dec(actual: Dec, expected: &str) {
    assert!(
        actual.compare(&d(expected)).is_eq(),
        "expected {expected}, got {actual:?}"
    );
}

fn assert_trade(status: &DayStatus, expected: &str) {
    let DayStatus::Traded { net_pnl } = status else {
        unreachable!("expected a traded pair, got {status:?}");
    };
    assert_dec(*net_pnl, expected);
}

fn day(decision_ms: u64) -> Day {
    let bars = std::array::from_fn(|hour| {
        let start_ms = decision_ms + hour as u64 * HOUR;
        Bar {
            start_ms,
            open: d("100"),
            high: d("120"),
            low: d("80"),
            close: d(if hour == 23 { "90" } else { "100" }),
            funding_ms: start_ms,
            funding_rate: d("0"),
        }
    });
    Day {
        decision_ms,
        delay_hours: 0,
        long: Leg {
            market: Market::Btc,
            size_decimals: 3,
            bars,
        },
        short: Leg {
            market: Market::Eth,
            size_decimals: 3,
            bars,
        },
    }
}

#[test]
fn repeated_rankings_match_python_cash_and_count_each_pair_once() {
    let result = ibs_v1(&[day(DAY), day(2 * DAY), day(3 * DAY)], Scenario::Base).unwrap();
    assert_eq!(result.days.len(), 3);
    assert_eq!(result.equity.len(), 76);
    assert_dec(*result.equity.last().unwrap(), "99.80578");
    assert_dec(result.fees, ".13446");
    for pair in result.days {
        assert_dec(pair.long_quantity, ".249");
        assert_dec(pair.short_quantity, ".249");
        assert_trade(&pair.status, "-.06474");
    }
}

#[test]
fn rejects_both_legs_on_minimum_or_imbalance() {
    for (precision, status) in [(0, DayStatus::BelowMinimum), (1, DayStatus::Imbalanced)] {
        let mut input = day(DAY);
        input.long.size_decimals = precision;
        let result = ibs_v1(&[input], Scenario::Base).unwrap();
        assert_eq!(
            std::mem::discriminant(&result.days[0].status),
            std::mem::discriminant(&status)
        );
        assert_eq!(result.equity.len(), 1);
        assert_dec(result.equity[0], "100");
        assert_dec(result.fees, "0");
    }
}

#[test]
fn funds_exit_boundary_once_and_excludes_entry_boundary() {
    let mut first = day(DAY);
    let mut second = day(2 * DAY);
    first.long.bars[24].funding_rate = d(".01");
    second.long.bars[0].funding_rate = d(".01");
    let result = ibs_v1(&[first, second], Scenario::Base).unwrap();
    assert_dec(result.funding_paid, ".249");
    assert_trade(&result.days[0].status, "-.31374");
}

#[test]
fn rejects_malformed_or_overlapping_inputs() {
    let mut input = day(DAY);
    input.short.bars[5].funding_ms += HOUR;
    assert!(matches!(
        ibs_v1(&[input], Scenario::Base),
        Err(Error::InvalidDay)
    ));
    assert!(matches!(
        ibs_v1(&[day(DAY), day(DAY)], Scenario::Base),
        Err(Error::InvalidDay)
    ));
}

#[test]
fn rejects_insolvency_in_either_independent_sleeve() {
    let mut input = day(DAY);
    input.short.bars[1].high = d("400");
    input.long.bars[1].high = d("400");
    input.long.bars[1].close = d("400");
    assert!(matches!(
        ibs_v1(&[input], Scenario::Base),
        Err(Error::Insolvent)
    ));
}

#[test]
fn delayed_stress_matches_python_and_discards_intrabar_funding_receipts() {
    let mut input = day(DAY);
    input.delay_hours = 1;
    for leg in [&mut input.long, &mut input.short] {
        for bar in &mut leg.bars {
            bar.start_ms += HOUR;
            bar.funding_ms += HOUR;
        }
        leg.bars[0].funding_ms += 1;
        leg.bars[0].funding_rate = d(".01");
    }
    let result = ibs_v1(&[input], Scenario::Stress).unwrap();
    let pair = &result.days[0];
    assert_eq!(pair.entry_ms, DAY + HOUR);
    assert_eq!(pair.exit_ms, 2 * DAY + HOUR);
    assert_dec(pair.long_quantity, ".249");
    assert_dec(pair.short_quantity, ".250");
    assert_dec(result.fees, ".08982");
    assert_dec(result.funding_paid, ".249");
    assert_trade(&pair.status, "-.43862");
}
