#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::float_cmp,
    clippy::float_arithmetic,
    clippy::disallowed_types
)]

use glitch_lab::lead_lag::{Declaration, Outcome, evaluate};
use glitch_stats::lead_lag::TrialOutcome;
use serde_json::{Value, json};

fn declaration() -> Declaration {
    serde_json::from_value(json!({"grid":{"lags_ms":[0,10,20,30]},"quantum_exponent":-2})).unwrap()
}

fn replay(quotes: Value) -> Value {
    json!({
        "archive":{"declaration_sha256":"a".repeat(64),"summary_sha256":"b".repeat(64),
                   "records":20,"raw_bytes":1000,"trade_events":0,"complete":true,
                   "continuous_connection":true,"live_eligible":false},
        "request":{"follower":"ETH","start_ms":0,"end_ms":350,"max_quote_gap_ms":110,
                   "max_source_age_ms":100,"max_clock_divergence_ms":1},
        "quotes":quotes
    })
}

fn quotes() -> Value {
    let quote = |receipt_ms, source_ms, midpoint| {
        json!({"receipt_ms":receipt_ms,
        "source_ms":source_ms,"midpoint":midpoint})
    };
    json!({
        "btc":[quote(0,0,"100"),quote(100,100,"100.999"),quote(100,100,"101"),
               quote(200,200,"99"),quote(300,300,"102")],
        "follower":[quote(30,10,"200"),quote(130,110,"201"),quote(230,210,"199"),
                    quote(330,310,"202")],
        "max_receipt_age_ms":20,"max_clock_divergence_ms":1
    })
}

#[test]
fn same_quotes_recover_distinct_clock_lags_and_exact_covariation() {
    let input = serde_json::from_value(replay(quotes())).unwrap();
    let report = evaluate(&declaration(), &input).unwrap();
    for (clock, lag) in report.clocks.iter().zip([10, 30]) {
        assert_eq!(clock.best_lags_ms, [lag]);
        assert_eq!(clock.trials.len(), 4);
        let matching = clock.trials.iter().find(|row| row.lag_ms == lag).unwrap();
        let Outcome::Estimated {
            result:
                TrialOutcome::Measured {
                    covariance,
                    normalized_score,
                    overlap_pairs,
                },
        } = matching.outcome
        else {
            panic!("expected a measured score at the known lag");
        };
        assert_eq!(covariance, 140_000.0);
        assert_eq!(overlap_pairs, 3);
        assert!((normalized_score - 1.0).abs() < 1e-14);
    }
    assert_eq!(report.max_receipt_age_ms, Some(20));
    assert_eq!(report.clocks[0].clock, glitch_lab::lead_lag::Clock::Source);
    assert_eq!(report.clocks[1].clock, glitch_lab::lead_lag::Clock::Receipt);
    assert_eq!(report.archive.summary_sha256, "b".repeat(64));
}

#[test]
fn retains_all_trials_for_missing_coverage_and_inexact_conversion() {
    let mut off_grid = quotes();
    *off_grid.pointer_mut("/btc/2/midpoint").unwrap() = json!("101.001");
    let mut beyond_binary64 = quotes();
    *beyond_binary64.pointer_mut("/btc/2/midpoint").unwrap() = json!("90071992547509.93");
    for (input, reason) in [
        (Value::Null, Outcome::Unavailable {}),
        (off_grid, Outcome::InvalidSamples {}),
        (beyond_binary64, Outcome::InvalidSamples {}),
    ] {
        let input = serde_json::from_value(replay(input)).unwrap();
        let report = evaluate(&declaration(), &input).unwrap();
        for clock in report.clocks {
            assert!(clock.best_lags_ms.is_empty());
            assert_eq!(
                clock
                    .trials
                    .iter()
                    .map(|row| row.lag_ms)
                    .collect::<Vec<_>>(),
                [0, 10, 20, 30]
            );
            assert!(clock.trials.iter().all(|row| row.outcome == reason));
        }
    }
}

#[test]
fn rejects_bad_grid_and_unknown_fields() {
    let input = serde_json::from_value(replay(quotes())).unwrap();
    let mut declaration = declaration();
    declaration.grid.lags_ms = vec![10, 10];
    assert!(evaluate(&declaration, &input).is_err());
    let mut report = serde_json::to_value(evaluate(&self::declaration(), &input).unwrap()).unwrap();
    report
        .pointer_mut("/clocks/0/trials/0/outcome")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<glitch_lab::lead_lag::Report>(report).is_err());
    let mut invalid = replay(quotes());
    invalid
        .pointer_mut("/quotes/btc/0")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<glitch_data::lead_lag::PairReplay>(invalid).is_err());
}
