#![allow(clippy::unwrap_used)]

use glitch_polymarket::{Decimal, Error, Market, MarketSpec, ProbabilityBounds, horizon_coherence};

const CLOSE: u64 = 14_400_000;
const NOW: u64 = CLOSE - 120_000;

fn d(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn spec(duration: u64, identity: u8, strike: &str) -> MarketSpec {
    MarketSpec {
        asset: "BTC".into(),
        condition_id: format!("0x{identity:064x}"),
        up_token: (identity * 2).to_string(),
        down_token: (identity * 2 + 1).to_string(),
        start_ms: CLOSE - duration,
        end_ms: CLOSE,
        strike: d(strike),
        oracle: "chainlink_twap60".into(),
        twap_seconds: 60,
        rule_hash: format!("{duration:064x}"),
        tick_size: d("0.01"),
        min_shares: d("1"),
        fee_rate: d("0.07"),
        fee_exponent: 1,
        up_inclusive: true,
    }
}

fn bounds(market: &Market, time: u64, low: &str, high: &str) -> ProbabilityBounds {
    ProbabilityBounds::new(
        market.spec().condition_id.clone(),
        market.spec().rule_hash.clone(),
        time,
        d(low),
        d(high),
    )
    .unwrap()
}

#[test]
fn measures_minimum_reversal_and_uses_a_strict_decimal_cost_boundary() {
    let short = Market::new(spec(300_000, 1, "100")).unwrap();
    let medium = Market::new(spec(900_000, 2, "101")).unwrap();
    let long = Market::new(spec(14_400_000, 3, "100")).unwrap();
    let a = (&short, &bounds(&short, NOW, "0.3", "0.4"));
    let b = (&medium, &bounds(&medium, NOW, "0.45", "0.5"));
    let c = (&long, &bounds(&long, NOW, "0.2", "0.25"));
    for (left, right) in [(a, b), (b, a), (a, c), (c, a)] {
        let diagnostic = horizon_coherence(left, right, d("0.05")).unwrap();
        assert_eq!(diagnostic.gap, d("0.05"));
        assert!(!diagnostic.exceeds_cost);
        assert!(
            horizon_coherence(left, right, d("0.049999999999999999"))
                .unwrap()
                .exceeds_cost
        );
    }
    let overlapping = bounds(&medium, NOW, "0.39", "0.5");
    assert_eq!(
        horizon_coherence(a, (&medium, &overlapping), d("0"))
            .unwrap()
            .gap,
        d("0")
    );
}

#[test]
fn rejects_incompatible_payoffs_and_unbound_or_asynchronous_bounds() {
    let short = Market::new(spec(300_000, 1, "100")).unwrap();
    let a = (&short, &bounds(&short, NOW, "0.3", "0.4"));
    let base = spec(900_000, 2, "101");
    let mut different_close = base.clone();
    different_close.end_ms += 1;
    different_close.start_ms += 1;
    let mut different_asset = base.clone();
    different_asset.asset = "ETH".into();
    let mut different_tie = base.clone();
    different_tie.up_inclusive = false;
    let mut hourly = spec(3_600_000, 4, "101");
    hourly.oracle = "binance_candle".into();
    hourly.twap_seconds = 0;
    for spec in [different_close, different_asset, different_tie, hourly] {
        let other = Market::new(spec).unwrap();
        assert_eq!(
            horizon_coherence(a, (&other, &bounds(&other, NOW, "0.4", "0.5")), d("0")),
            Err(Error::Rules)
        );
    }

    let medium = Market::new(base).unwrap();
    let stale = bounds(&medium, NOW - 1, "0.4", "0.5");
    assert_eq!(
        horizon_coherence(a, (&medium, &stale), d("0")),
        Err(Error::Timing)
    );
    let wrong = bounds(&short, NOW, "0.4", "0.5");
    assert_eq!(
        horizon_coherence(a, (&medium, &wrong), d("0")),
        Err(Error::Identity)
    );
    let b = (&medium, &bounds(&medium, NOW, "0.4", "0.5"));
    assert_eq!(horizon_coherence(a, b, d("1.01")), Err(Error::Buffer));
}
