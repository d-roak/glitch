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

fn chronological_declaration() -> glitch_lab::lead_lag::ChronologicalDeclaration {
    serde_json::from_value(json!({
        "estimator": declaration(),
        "early": replay(Value::Null).get("request").unwrap(),
        "later_start_ms": 451,
    }))
    .unwrap()
}

fn later_replay(mut quotes: Value) -> Value {
    for market in ["btc", "follower"] {
        if let Some(rows) = quotes.get_mut(market).and_then(Value::as_array_mut) {
            for quote in rows {
                for key in ["receipt_ms", "source_ms"] {
                    quote[key] = json!(quote[key].as_u64().unwrap() + 451);
                }
            }
        }
    }
    let mut input = replay(quotes);
    *input.pointer_mut("/request/start_ms").unwrap() = json!(451);
    *input.pointer_mut("/request/end_ms").unwrap() = json!(801);
    input
}

#[test]
fn chronological_comparison_retains_all_lags_and_distinguishes_changed_peaks() {
    use glitch_lab::lead_lag::{Stability, evaluate_chronological};

    let early = serde_json::from_value(replay(quotes())).unwrap();
    let mut later = later_replay(quotes());
    for quote in later
        .pointer_mut("/quotes/follower")
        .unwrap()
        .as_array_mut()
        .unwrap()
    {
        // Keep the source lag but shorten the receipt lag in the second block.
        quote["receipt_ms"] = json!(quote["receipt_ms"].as_u64().unwrap() - 10);
    }
    let later = serde_json::from_value(later).unwrap();
    let report = evaluate_chronological(&chronological_declaration(), &early, &later).unwrap();

    assert_eq!(
        report.stability,
        [Stability::SamePeaks, Stability::ChangedPeaks]
    );
    assert_eq!(report.early.clocks[0].best_lags_ms, [10]);
    assert_eq!(report.later.clocks[1].best_lags_ms, [20]);
    for block in [&report.early, &report.later] {
        for clock in &block.clocks {
            assert_eq!(
                clock
                    .trials
                    .iter()
                    .map(|trial| trial.lag_ms)
                    .collect::<Vec<_>>(),
                [0, 10, 20, 30]
            );
        }
    }

    let mut serialized = serde_json::to_value(report).unwrap();
    assert_eq!(
        serialized.get("evidence_class"),
        Some(&json!("exploratory"))
    );
    serialized
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(
        serde_json::from_value::<glitch_lab::lead_lag::ChronologicalReport>(serialized).is_err()
    );
}

#[test]
fn chronological_comparison_rejects_overlap_mismatched_inputs_and_retains_unavailable_rows() {
    use glitch_lab::lead_lag::{Stability, evaluate_chronological};

    let mut declaration = chronological_declaration();
    let early = serde_json::from_value(replay(quotes())).unwrap();
    let later = serde_json::from_value(later_replay(Value::Null)).unwrap();
    let report = evaluate_chronological(&declaration, &early, &later).unwrap();
    assert_eq!(report.stability, [Stability::Unavailable; 2]);
    for clock in report.later.clocks {
        assert_eq!(clock.trials.len(), 4);
        assert!(
            clock
                .trials
                .iter()
                .all(|trial| trial.outcome == Outcome::Unavailable {})
        );
    }

    declaration.later_start_ms = 450;
    assert!(declaration.requests().is_err());
    declaration.later_start_ms = u64::MAX;
    assert!(declaration.requests().is_err());
    let declaration = chronological_declaration();
    assert!(evaluate_chronological(&declaration, &later, &early).is_err());

    let mut drifted = later_replay(Value::Null);
    *drifted.pointer_mut("/request/max_quote_gap_ms").unwrap() = json!(111);
    assert!(
        evaluate_chronological(
            &declaration,
            &early,
            &serde_json::from_value(drifted).unwrap()
        )
        .is_err()
    );
    let mut different_archive = later_replay(Value::Null);
    *different_archive
        .pointer_mut("/archive/summary_sha256")
        .unwrap() = json!("c".repeat(64));
    assert!(
        evaluate_chronological(
            &declaration,
            &early,
            &serde_json::from_value(different_archive).unwrap()
        )
        .is_err()
    );
}

fn shift_declaration() -> glitch_lab::lead_lag::ShiftDeclaration {
    serde_json::from_value(json!({
        "estimator": declaration(),
        "request": replay(Value::Null).get("request").unwrap(),
        "follower_shifts_ms": [-500, 100],
    }))
    .unwrap()
}

#[test]
fn shifted_placebo_preserves_every_lag_and_counts_only_shifted_overlaps() {
    use glitch_lab::lead_lag::evaluate_shifts;

    let report = evaluate_shifts(
        &shift_declaration(),
        &serde_json::from_value(replay(quotes())).unwrap(),
    )
    .unwrap();
    assert_eq!(report.observed.clocks[0].best_lags_ms, [10]);
    assert_eq!(report.observed.clocks[1].best_lags_ms, [30]);
    let [negative, positive] = report.placebos.as_slice() else {
        panic!("expected both declared placebos");
    };
    assert_eq!(negative.follower_shift_ms, -500);
    assert_eq!(positive.follower_shift_ms, 100);
    for placebo in [negative, positive] {
        for clock in &placebo.clocks {
            assert_eq!(
                clock
                    .trials
                    .iter()
                    .map(|trial| trial.lag_ms)
                    .collect::<Vec<_>>(),
                [0, 10, 20, 30]
            );
        }
    }
    for clock in &negative.clocks {
        assert!(clock.trials.iter().all(|trial| trial.outcome
            == Outcome::Estimated {
                result: TrialOutcome::NoOverlap {},
            }));
    }
    for (clock, index) in positive.clocks.iter().zip([1, 3]) {
        let Outcome::Estimated {
            result:
                TrialOutcome::Measured {
                    covariance,
                    overlap_pairs,
                    ..
                },
        } = clock.trials.get(index).unwrap().outcome
        else {
            panic!("expected shifted increments to overlap");
        };
        // At the original matching lag, the +100 ms shift moves each
        // follower increment onto the subsequent BTC interval.
        assert_eq!(covariance, -80_000.0);
        assert_eq!(overlap_pairs, 2);
    }
}

#[test]
fn shifted_placebo_rejects_overlapping_grids_and_retains_unavailable_coverage() {
    use glitch_lab::lead_lag::{ShiftDeclaration, ShiftReport, evaluate_shifts};

    let input = serde_json::from_value(replay(Value::Null)).unwrap();
    let mut declaration = shift_declaration();
    for shifts in [
        vec![],
        vec![0],
        vec![-30],
        vec![30],
        vec![100, 100],
        vec![100, -500],
    ] {
        declaration.follower_shifts_ms = shifts;
        assert!(evaluate_shifts(&declaration, &input).is_err());
    }
    let mut declaration = shift_declaration();
    declaration.request.end_ms += 1;
    assert!(evaluate_shifts(&declaration, &input).is_err());

    let report = evaluate_shifts(&shift_declaration(), &input).unwrap();
    assert!(
        report
            .placebos
            .iter()
            .flat_map(|row| &row.clocks)
            .all(|clock| {
                clock.trials.len() == 4
                    && clock
                        .trials
                        .iter()
                        .all(|trial| trial.outcome == Outcome::Unavailable {})
            })
    );
    let mut encoded = serde_json::to_value(report).unwrap();
    encoded
        .pointer_mut("/placebos/0")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<ShiftReport>(encoded).is_err());
    let mut encoded = serde_json::to_value(shift_declaration()).unwrap();
    encoded
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<ShiftDeclaration>(encoded).is_err());
}
