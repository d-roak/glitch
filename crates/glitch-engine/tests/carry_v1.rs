#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_engine::carry_v1::{Candle, CarryError, FeeSchedule, Funding, Options, simulate};
use glitch_num::Dec;

const HOUR: u64 = 3_600_000;

fn d(value: &str) -> Dec {
    Dec::parse(value).unwrap()
}

fn bars(prices: [&str; 3]) -> [Candle; 3] {
    std::array::from_fn(|i| Candle {
        start_ms: i as u64 * HOUR,
        end_ms: (i as u64 + 1) * HOUR,
        open: d(prices[i]),
        high: d(prices[i]),
        low: d(prices[i]),
        close: d(prices[i]),
        volume: d("1"),
        trades: 1,
    })
}

fn events(rates: [&str; 3]) -> [Funding; 3] {
    std::array::from_fn(|i| Funding {
        time_ms: i as u64 * HOUR,
        rate: d(rates[i]),
    })
}

fn options() -> Options {
    Options {
        sz_decimals: 3,
        fees: FeeSchedule::Base,
        credit_funding: true,
    }
}

#[test]
fn matches_python_flat_price_cash_ledgers_and_signed_funding() {
    let prices = bars(["100"; 3]);
    for (rate, expected_funding, expected_cash) in [
        ("0", "0", "99.92281"),
        ("0.01", "0.498", "100.42081"),
        ("-0.01", "-0.498", "99.42481"),
    ] {
        let result = simulate(&prices, &prices, &events([rate; 3]), options()).unwrap();
        assert_eq!(
            result.quantity.compare(&d("0.249")),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            result.fees_usdc.compare(&d("0.05727")),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            result.funding_received_usdc.compare(&d(expected_funding)),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            result.final_equity_usdc.compare(&d(expected_cash)),
            std::cmp::Ordering::Equal
        );
        assert!(!result.live_eligible());
    }
}

#[test]
fn independently_rejects_margin_failure_even_when_spot_rises() {
    let prices = bars(["100", "1000", "1000"]);
    assert_eq!(
        simulate(&prices, &prices, &events(["0"; 3]), options()).unwrap_err(),
        CarryError::PerpMaintenance,
    );
}

#[test]
fn checks_intrabar_margin_before_funding_but_ignores_terminal_high() {
    let spot = bars(["100"; 3]);
    let mut perp = spot;
    perp[0].high = d("500");
    let mut funding = events(["100", "0", "0"]);
    funding[0].time_ms = 1;
    assert_eq!(
        simulate(&spot, &perp, &funding, options()).unwrap_err(),
        CarryError::PerpMaintenance
    );
    perp = spot;
    perp[2].high = d("5000");
    assert!(simulate(&spot, &perp, &funding, options()).is_ok());
}

#[test]
fn rejects_missing_funding_and_spot_exit_dust() {
    let prices = bars(["100", "100", "30"]);
    let funding = events(["0"; 3]);
    assert_eq!(
        simulate(&prices, &prices, &funding[..2], options()).unwrap_err(),
        CarryError::FundingCoverage
    );
    assert_eq!(
        simulate(&prices, &prices, &funding, options()).unwrap_err(),
        CarryError::SpotExitMinimum
    );
}

#[test]
fn funding_boundaries_and_receipt_suppression() {
    let prices = bars(["100"; 3]);
    let mut funding = events(["0.01", "-0.01", "100"]);
    funding[0].time_ms = 1;
    funding[2].time_ms += 1;
    let base = simulate(&prices, &prices, &funding, options()).unwrap();
    let diagnostic = simulate(
        &prices,
        &prices,
        &funding,
        Options {
            credit_funding: false,
            ..options()
        },
    )
    .unwrap();
    assert_eq!(
        base.funding_received_usdc.compare(&d("0")),
        std::cmp::Ordering::Equal
    );
    assert_eq!(
        diagnostic.funding_received_usdc.compare(&d("-0.249")),
        std::cmp::Ordering::Equal
    );
}

#[test]
fn rejects_inactive_or_misaligned_candles() {
    let spot = bars(["100"; 3]);
    let funding = events(["0"; 3]);
    let mut perp = spot;
    perp[1].trades = 0;
    assert_eq!(
        simulate(&spot, &perp, &funding, options()).unwrap_err(),
        CarryError::CandleLiquidity
    );
    perp[1] = perp[0];
    assert_eq!(
        simulate(&spot, &perp, &funding, options()).unwrap_err(),
        CarryError::CandleWindow
    );
}

#[test]
fn matches_python_decimal_text_with_moving_basis_and_stress_costs() {
    fn moving_bars(prices: [&str; 3]) -> [Candle; 3] {
        let mut candles = bars(prices);
        for candle in &mut candles {
            candle.high = candle.open.checked_add(&d("2")).unwrap();
            candle.low = candle.open.checked_sub(&d("3")).unwrap();
            candle.close = candle.open.checked_add(&d("1")).unwrap();
        }
        candles
    }
    let spot = moving_bars(["23.457", "23.199", "21.34"]);
    let perp = moving_bars(["23.54", "23.21", "21.42"]);
    let funding = events(["0.1", "-0.00072", "0.00131"]);
    for (fees, expected) in [
        (
            FeeSchedule::Base,
            [
                "-0.05876887346158400",
                "-0.0788514818343389609195189900",
                "-0.01592025072",
                "-2.26372156912",
                "2.2478013184",
                "0.01208441520",
                "0.054933037941584",
                "1.0648",
                "70.135114142063376",
                "99.941231126538416",
            ],
        ),
        (
            FeeSchedule::Stress,
            [
                "-0.1898756714865600",
                "-0.1898756714865600",
                "-0.0922400424",
                "-2.2984225704",
                "2.206182528",
                "0.01206625680",
                "0.10970188588656",
                "1.0632",
                "70.11128496871984",
                "99.81012432851344",
            ],
        ),
    ] {
        let result = simulate(
            &spot,
            &perp,
            &funding,
            Options {
                fees,
                sz_decimals: 4,
                ..options()
            },
        )
        .unwrap();
        let actual = [
            result.return_pct,
            result.drawdown_pct,
            result.basis_pnl_usdc,
            result.spot_pnl_usdc,
            result.perp_pnl_usdc,
            result.funding_received_usdc,
            result.fees_usdc,
            result.quantity,
            result.perp_min_buffer_usdc,
            result.final_equity_usdc,
        ];
        assert_eq!(
            actual.map(|decimal| decimal.to_canonical_string()),
            expected
        );
        assert!(result.fee_accounting.contains("feeToken"));
        assert!(result.funding_accounting.contains("oracle"));
    }
}

#[test]
fn rejects_unfunded_perps_minimums_and_post_funding_margin_failure() {
    let spot = bars(["100"; 3]);
    let funding = events(["0"; 3]);
    assert_eq!(
        simulate(&spot, &bars(["1000"; 3]), &funding, options()).unwrap_err(),
        CarryError::PerpEntryCollateral
    );
    assert_eq!(
        simulate(&spot, &bars(["10"; 3]), &funding, options()).unwrap_err(),
        CarryError::EntryMinimum
    );
    assert_eq!(
        simulate(&spot, &spot, &events(["-4"; 3]), options()).unwrap_err(),
        CarryError::PerpMaintenance
    );
    assert!(simulate(&spot, &bars(["100", "100", "30"]), &funding, options()).is_ok());
}
