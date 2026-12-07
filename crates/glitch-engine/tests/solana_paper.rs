#![allow(clippy::unwrap_used, reason = "assert deterministic fixture results")]

use glitch_engine::solana_paper::{
    Costs, Outcome, Reject, ReserveObservation, Reserves, Side, evaluate_fill,
};
use glitch_num::Dec;

fn d(value: &str) -> Dec {
    Dec::parse(value).unwrap()
}

fn costs() -> Costs {
    Costs {
        dex_fee: d("0.003"),
        network_fee: d("0.10"),
        priority_fee: d("0.02"),
        tip: d("0.03"),
        slippage_cap: d("0.10"),
        quote_decimals: 2,
        base_decimals: 2,
    }
}

fn observation(time_ms: u64, base: &str, quote: &str) -> ReserveObservation {
    ReserveObservation {
        available_ms: time_ms,
        reserves: Some(Reserves {
            observed_ms: time_ms,
            base: d(base),
            quote: d(quote),
        }),
    }
}

#[test]
fn uses_first_observation_after_delay_and_charges_both_legs() {
    let tape = [
        observation(999, "1000", "1000"),
        observation(1999, "1000", "1000"),
        observation(2000, "1000", "1100"),
        observation(2001, "1000", "9999"),
    ];
    let Outcome::Filled(buy) =
        evaluate_fill(&tape, 1000, 1000, 50, Side::Buy, d("11"), costs()).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(buy.available_ms, 2000);
    assert_eq!(buy.dex_fee.to_canonical_string(), "0.04");
    assert_eq!(buy.output.to_canonical_string(), "9.86");
    assert_eq!(buy.quote_cash_change.to_canonical_string(), "-11.15");

    let Outcome::Filled(sell) =
        evaluate_fill(&tape[..3], 1900, 100, 50, Side::Sell, buy.output, costs()).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(sell.dex_fee.to_canonical_string(), "0.03");
    assert_eq!(sell.output.to_canonical_string(), "10.70");
    assert_eq!(sell.quote_cash_change.to_canonical_string(), "10.55");
}

#[test]
fn rejects_thin_liquidity_without_selecting_a_later_favorable_snapshot() {
    let tape = [
        observation(2000, "20", "20"),
        observation(2001, "10000", "10000"),
    ];
    assert!(matches!(
        evaluate_fill(&tape, 1000, 1000, 50, Side::Buy, d("10"), costs()).unwrap(),
        Outcome::Rejected {
            reason: Reject::SlippageCap,
            available_ms: Some(2000)
        }
    ));
}

#[test]
fn preserves_missing_stale_and_unobserved_fill_evidence() {
    let missing = ReserveObservation {
        available_ms: 2000,
        reserves: None,
    };
    let stale = ReserveObservation {
        available_ms: 2000,
        reserves: Some(Reserves {
            observed_ms: 1999,
            base: d("1000"),
            quote: d("1000"),
        }),
    };
    for (tape, reason) in [
        (vec![missing], Reject::MissingReserves),
        (vec![stale], Reject::StaleReserves),
        (
            vec![observation(2001, "1000", "1000")],
            Reject::NoObservation,
        ),
    ] {
        let outcome = evaluate_fill(&tape, 1000, 1000, 0, Side::Buy, d("10"), costs()).unwrap();
        assert!(matches!(outcome, Outcome::Rejected { reason: actual, .. } if actual == reason));
    }
}

#[test]
fn rejects_ambiguous_time_precision_and_misaligned_amounts() {
    let sample = observation(2000, "1000", "1000");
    assert!(evaluate_fill(&[sample; 2], 1000, 1000, 50, Side::Buy, d("10"), costs()).is_err());
    assert!(evaluate_fill(&[sample], 1000, 1000, 50, Side::Buy, d("10.001"), costs()).is_err());
    let future = ReserveObservation {
        available_ms: 2000,
        reserves: observation(2001, "1000", "1000").reserves,
    };
    assert!(evaluate_fill(&[future], 1000, 1000, 50, Side::Buy, d("10"), costs()).is_err());
}

#[test]
fn checks_slippage_against_actual_rounded_output_excluding_dex_fee() {
    let tape = [observation(2000, "1000", "1000")];
    let mut policy = costs();
    policy.dex_fee = d("0");
    policy.slippage_cap = d("0.01");
    assert!(matches!(
        evaluate_fill(&tape, 1000, 1000, 50, Side::Buy, d("1"), policy).unwrap(),
        Outcome::Filled(_)
    ));
    policy.slippage_cap = d("0.0099");
    assert!(matches!(
        evaluate_fill(&tape, 1000, 1000, 50, Side::Buy, d("1"), policy).unwrap(),
        Outcome::Rejected {
            reason: Reject::SlippageCap,
            ..
        }
    ));
}
