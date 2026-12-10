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

mod delayed_returns {
    use super::*;
    use glitch_lab::lead_lag::returns::{ReturnDeclaration, evaluate_returns};

    fn plan() -> Value {
        json!({
            "request": {"follower":"ETH","start_ms":0,"end_ms":4100,"max_quote_gap_ms":1100,
                        "max_source_age_ms":100,"max_clock_divergence_ms":1},
            "decision_ms":3000,"delay_ms":1100,"measured_latency_ms":100,
            "lookbacks_ms":[1000,1500],"horizon_ms":1000
        })
    }

    fn input(book: Value) -> Value {
        let q = |receipt_ms, source_ms, midpoint| json!({"receipt_ms":receipt_ms,"source_ms":source_ms,"midpoint":midpoint});
        let mut input = replay(json!({
            "btc":[q(850,850,"99"),q(950,950,"100"),q(1899,1899,"100.1"),
                   q(1899,1899,"100.125"),book,q(2750,2750,"101"),
                   q(3700,3700,"102"),q(4100,4100,"103")],
            "follower":[q(100,100,"198"),q(1100,1100,"198"),q(2100,2100,"199"),
                        q(3000,3000,"200"),q(3999,3999,"199.875"),q(4100,4100,"999")],
            "max_receipt_age_ms":100,"max_clock_divergence_ms":1
        }));
        *input.pointer_mut("/request").unwrap() = plan().pointer("/request").unwrap().clone();
        input
    }

    #[test]
    fn exact_returns_and_targets_use_separate_receipt_windows() {
        let plan = serde_json::from_value(plan()).unwrap();
        let mut raw = input(json!({"receipt_ms":1900,"source_ms":1800,"midpoint":"999"}));
        *raw.pointer_mut("/quotes/btc/2/source_ms").unwrap() = json!(1799);
        *raw.pointer_mut("/quotes/btc/3/source_ms").unwrap() = json!(1799);
        let report = |value| {
            let input = serde_json::from_value(value).unwrap();
            serde_json::to_value(evaluate_returns(&plan, &input).unwrap()).unwrap()
        };
        let first = report(raw.clone());
        assert_eq!(
            first.pointer("/trials/0/lookback_ms").unwrap(),
            &json!(1000)
        );
        assert_eq!(
            first.pointer("/trials/0/btc_return").unwrap(),
            &json!({
                "start_receipt_ms":850,"end_receipt_ms":1899,"change":"1.125","base":"99"
            })
        );
        assert_eq!(
            first.pointer("/trials/1/lookback_ms").unwrap(),
            &json!(1500)
        );
        assert!(first.pointer("/trials/1/btc_return").unwrap().is_null());
        assert_eq!(
            first.pointer("/target").unwrap(),
            &json!({
                "start_receipt_ms":3000,"end_receipt_ms":3999,"change":"-0.125","base":"200"
            })
        );
        *raw.pointer_mut("/quotes/btc/4/midpoint").unwrap() = json!("invalid");
        *raw.pointer_mut("/quotes/follower/4/midpoint").unwrap() = json!("201");
        let changed = report(raw);
        assert_eq!(
            first.pointer("/trials").unwrap(),
            changed.pointer("/trials").unwrap()
        );
        assert_eq!(changed.pointer("/target/change").unwrap(), &json!("1"));
    }

    #[test]
    fn delayed_bbo_ofi_counts_boundary_and_ties_in_archive_order() {
        let declaration = serde_json::from_value(plan()).unwrap();
        let mut raw = input(json!({"receipt_ms":1900,"source_ms":1800,"midpoint":"999"}));
        let bbo = |bid_price, bid_size, ask_size| {
            json!({
                "bid_price":bid_price,"bid_size":bid_size,"ask_price":"101","ask_size":ask_size
            })
        };
        *raw.pointer_mut("/quotes/btc/1/receipt_ms").unwrap() = json!(900);
        *raw.pointer_mut("/quotes/btc/1/source_ms").unwrap() = json!(900);
        for (index, book) in [
            bbo("98", "1", "2"),
            bbo("98", "2", "2"),
            bbo("99", "3", "2"),
            bbo("99", "4", "3.125"),
            bbo("100", "999", "1"),
        ]
        .into_iter()
        .enumerate()
        {
            raw.pointer_mut(&format!("/quotes/btc/{index}"))
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert("bbo".into(), book);
        }
        let evaluate = |raw| evaluate_returns(&declaration, &serde_json::from_value(raw).unwrap());
        let report = evaluate(raw.clone()).unwrap();
        let ofi = report.trials.first().unwrap().btc_ofi.as_ref().unwrap();
        // The three updates contribute 1, 3 and -0.125. Average side depth
        // is the sum of all six displayed sizes divided by six.
        assert_eq!(ofi.normalized_numerator, "23.25");
        assert_eq!(ofi.depth_denominator, "16.125");
        assert!(ofi.approximate);
        assert!(report.trials.get(1).unwrap().btc_ofi.is_none());
        let mut encoded = serde_json::to_value(&report).unwrap();
        encoded
            .pointer_mut("/trials/0/btc_ofi")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(true));
        assert!(
            serde_json::from_value::<glitch_lab::lead_lag::returns::ReturnReport>(encoded).is_err()
        );

        // Exchange time is before the cutoff, but this malformed book was received at it.
        *raw.pointer_mut("/quotes/btc/4/bbo/bid_size").unwrap() = json!("invalid");
        assert_eq!(
            evaluate(raw.clone())
                .unwrap()
                .trials
                .first()
                .unwrap()
                .btc_ofi
                .as_ref(),
            Some(ofi)
        );
        *raw.pointer_mut("/quotes/btc/2/bbo").unwrap() = Value::Null;
        assert!(
            evaluate(raw.clone())
                .unwrap()
                .trials
                .first()
                .unwrap()
                .btc_ofi
                .is_none()
        );
        *raw.pointer_mut("/quotes/btc/2/bbo").unwrap() = bbo("99", "-3", "2");
        assert!(evaluate(raw).is_err());
    }

    #[test]
    fn declares_every_row_and_rejects_bad_plans_and_replays() {
        let mut raw = input(json!({"receipt_ms":1900,"source_ms":1900,"midpoint":"999"}));
        *raw.pointer_mut("/quotes").unwrap() = Value::Null;
        let empty = serde_json::from_value(raw.clone()).unwrap();
        let valid = serde_json::from_value(plan()).unwrap();
        let report = evaluate_returns(&valid, &empty).unwrap();
        assert_eq!(report.trials.len(), 2);
        assert!(report.trials.iter().all(|row| row.btc_return.is_none()));
        assert!(report.target.is_none());

        for (field, value) in [
            ("delay_ms", json!(1099)),
            ("lookbacks_ms", json!([1000, 1000])),
            ("lookbacks_ms", json!([31000])),
            ("horizon_ms", json!(u64::MAX)),
        ] {
            let mut invalid = plan();
            invalid.as_object_mut().unwrap().insert(field.into(), value);
            assert!(evaluate_returns(&serde_json::from_value(invalid).unwrap(), &empty).is_err());
        }

        let mut invalid = plan();
        invalid
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(true));
        assert!(serde_json::from_value::<ReturnDeclaration>(invalid).is_err());
        let mut serialized = serde_json::to_value(report).unwrap();
        serialized
            .pointer_mut("/trials/0")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(true));
        assert!(
            serde_json::from_value::<glitch_lab::lead_lag::returns::ReturnReport>(serialized)
                .is_err()
        );

        *raw.pointer_mut("/request/follower").unwrap() = json!("SOL");
        assert!(evaluate_returns(&valid, &serde_json::from_value(raw).unwrap()).is_err());
    }
}

fn blocked_declaration() -> glitch_lab::lead_lag::blocked::BlockDeclaration {
    let input = replay(Value::Null);
    let mut first = input.get("request").unwrap().clone();
    *first.get_mut("end_ms").unwrap() = json!(599_999);
    let mut second = first.clone();
    *second.get_mut("start_ms").unwrap() = json!(600_000);
    *second.get_mut("end_ms").unwrap() = json!(1_199_999);
    serde_json::from_value(json!({
        "estimator": declaration(),
        "blocks": [first, second],
        "follower_orders": [[1, 0]]
    }))
    .unwrap()
}

#[test]
fn blocked_placebo_rejects_identity_duplicate_and_nonpermutation_orders() {
    use glitch_lab::lead_lag::{StudyError, blocked::evaluate_blocks};

    for orders in [
        vec![],
        vec![vec![0, 1]],
        vec![vec![1, 1]],
        vec![vec![1, 0]; 2],
    ] {
        let mut plan = blocked_declaration();
        plan.follower_orders = orders;
        assert!(matches!(
            evaluate_blocks(&plan, &[]),
            Err(StudyError::BlockOrders)
        ));
    }
}

#[test]
fn blocked_placebo_preserves_intrabin_changes_and_retains_failed_rows() {
    use glitch_data::lead_lag::PairReplay;
    use glitch_lab::lead_lag::blocked::{BlockReport, evaluate_blocks};

    let plan = blocked_declaration();
    let mut early: PairReplay = serde_json::from_value(replay(quotes())).unwrap();
    early.request = *plan.blocks.first().unwrap();
    let mut late: PairReplay = serde_json::from_value(replay(quotes())).unwrap();
    late.request = *plan.blocks.last().unwrap();
    let paired = late.quotes.as_mut().unwrap();
    for quote in paired.btc.iter_mut().chain(&mut paired.follower) {
        quote.receipt_ms += 600_000;
        quote.source_ms += 600_000;
    }
    paired.follower.last_mut().unwrap().midpoint = "205".to_string();
    let mut replays = [early, late];
    let report = evaluate_blocks(&plan, &replays).unwrap();
    let trial = report.placebos.first().unwrap().blocks.first().unwrap();
    for (clock, lag) in trial.iter().zip([10, 30]) {
        let row = clock.trials.iter().find(|row| row.lag_ms == lag).unwrap();
        assert!(matches!(
            row.outcome,
            Outcome::Estimated {
                result: TrialOutcome::Measured {
                    covariance: 230_000.0,
                    overlap_pairs: 3,
                    ..
                }
            }
        ));
    }
    let encoded = serde_json::to_value(report).unwrap();
    assert!(serde_json::from_value::<BlockReport>(encoded.clone()).is_ok());
    let mut invalid = encoded;
    invalid
        .pointer_mut("/placebos/0")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<BlockReport>(invalid).is_err());

    replays.last_mut().unwrap().quotes = None;
    let report = evaluate_blocks(&plan, &replays).unwrap();
    for clocks in &report.placebos.first().unwrap().blocks {
        for clock in clocks {
            assert_eq!(clock.trials.len(), 4);
            assert!(
                clock
                    .trials
                    .iter()
                    .all(|trial| trial.outcome == Outcome::Unavailable {})
            );
        }
    }
}

#[test]
fn blocked_placebo_rejects_wrong_windows_and_mixed_archives() {
    use glitch_data::lead_lag::PairReplay;
    use glitch_lab::lead_lag::{StudyError, blocked::evaluate_blocks};

    let plan = blocked_declaration();
    let mut early: PairReplay = serde_json::from_value(replay(Value::Null)).unwrap();
    early.request = *plan.blocks.first().unwrap();
    let late: PairReplay = serde_json::from_value(replay(Value::Null)).unwrap();
    let mut replays = [early, late];
    assert!(matches!(
        evaluate_blocks(&plan, &replays),
        Err(StudyError::MismatchedReplay)
    ));
    let late = replays.last_mut().unwrap();
    late.request = *plan.blocks.last().unwrap();
    late.archive.summary_sha256 = "c".repeat(64);
    assert!(matches!(
        evaluate_blocks(&plan, &replays),
        Err(StudyError::MismatchedReplay)
    ));
}

#[test]
fn blocked_placebo_rejects_misaligned_overlapping_or_out_of_scale_bins() {
    use glitch_lab::lead_lag::{
        StudyError,
        blocked::{BlockDeclaration, evaluate_blocks},
    };

    let alterations: [fn(&mut BlockDeclaration); 3] = [
        |plan| {
            let bin = plan.blocks.last_mut().unwrap();
            bin.start_ms += 1;
            bin.end_ms += 1;
        },
        |plan| {
            let first = *plan.blocks.first().unwrap();
            *plan.blocks.last_mut().unwrap() = first;
        },
        |plan| {
            plan.estimator.grid.lags_ms.push(600_000);
        },
    ];
    for alter in alterations {
        let mut plan = blocked_declaration();
        alter(&mut plan);
        assert!(matches!(
            evaluate_blocks(&plan, &[]),
            Err(StudyError::BlockWindows)
        ));
    }
}

fn day_fixture() -> (
    glitch_lab::lead_lag::blocked::DayDeclaration,
    [glitch_data::lead_lag::PairReplay; 2],
) {
    use glitch_data::lead_lag::PairReplay;
    use glitch_lab::lead_lag::blocked::DayDeclaration;

    let mut comparison = blocked_declaration();
    let later_bin = comparison.blocks.last_mut().unwrap();
    later_bin.start_ms = 86_400_000;
    later_bin.end_ms = 86_999_999;
    let [mut first, mut later]: [PairReplay; 2] =
        [quotes(), quotes()].map(|quotes| serde_json::from_value(replay(quotes)).unwrap());
    later.request = *later_bin;
    first.request = *comparison.blocks.first().unwrap();
    later.archive.declaration_sha256 = "c".repeat(64);
    later.archive.summary_sha256 = "d".repeat(64);
    let paired = later.quotes.as_mut().unwrap();
    for quote in paired.btc.iter_mut().chain(&mut paired.follower) {
        quote.receipt_ms += 86_400_000;
        quote.source_ms += 86_400_000;
    }
    paired.follower.last_mut().unwrap().midpoint = "205".to_string();
    let archives = vec![first.archive.clone(), later.archive.clone()];
    (
        DayDeclaration {
            comparison,
            archives,
        },
        [first, later],
    )
}

#[test]
fn shuffled_days_align_both_clocks_and_keep_failed_lags() {
    use glitch_lab::lead_lag::blocked::{DayReport, evaluate_days};

    let (plan, mut replays) = day_fixture();
    let report = evaluate_days(&plan, &replays).unwrap();
    let placebo = report.comparison.placebos.first().unwrap();
    let first = placebo.blocks.first().unwrap();
    for (clock, lag) in first.iter().zip([10, 30]) {
        assert_eq!(clock.trials.len(), 4);
        let row = clock.trials.iter().find(|row| row.lag_ms == lag).unwrap();
        assert!(matches!(
            row.outcome,
            Outcome::Estimated {
                result: TrialOutcome::Measured {
                    covariance: 230_000.0,
                    overlap_pairs: 3,
                    ..
                }
            }
        ));
    }
    let mut encoded = serde_json::to_value(report).unwrap();
    assert!(serde_json::from_value::<DayReport>(encoded.clone()).is_ok());
    encoded
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<DayReport>(encoded).is_err());

    replays.last_mut().unwrap().quotes = None;
    let report = evaluate_days(&plan, &replays).unwrap();
    for clocks in &report.comparison.placebos.first().unwrap().blocks {
        for clock in clocks {
            assert_eq!(clock.trials.len(), 4);
            assert!(
                clock
                    .trials
                    .iter()
                    .all(|trial| trial.outcome == Outcome::Unavailable {})
            );
        }
    }
}

#[test]
fn shuffled_days_require_matched_utc_times_and_frozen_distinct_archives() {
    use glitch_lab::lead_lag::{
        StudyError,
        blocked::{DayDeclaration, evaluate_days},
    };

    let (plan, mut replays) = day_fixture();
    let mut wrong_slot = plan.clone();
    let bin = wrong_slot.comparison.blocks.last_mut().unwrap();
    bin.start_ms += 600_000;
    bin.end_ms += 600_000;
    assert!(matches!(
        evaluate_days(&wrong_slot, &replays),
        Err(StudyError::DayWindows)
    ));

    let mut repeated_archive = plan.clone();
    *repeated_archive.archives.last_mut().unwrap() = plan.archives.first().unwrap().clone();
    assert!(matches!(
        evaluate_days(&repeated_archive, &replays),
        Err(StudyError::DayArchives)
    ));

    replays.last_mut().unwrap().archive.summary_sha256 = "e".repeat(64);
    assert!(matches!(
        evaluate_days(&plan, &replays),
        Err(StudyError::MismatchedReplay)
    ));

    let mut encoded = serde_json::to_value(plan).unwrap();
    encoded
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<DayDeclaration>(encoded).is_err());
}

#[test]
fn aggregate_placebo_averages_signed_scores_at_each_common_lag() {
    use glitch_lab::lead_lag::blocked::{AggregateStatistic, evaluate_days};

    let (mut plan, mut replays) = day_fixture();
    plan.comparison.aggregate_statistic = Some(AggregateStatistic::MaxAbsoluteMeanSignedHyV1);
    // Opposite follower changes on the second day cancel the first day's
    // normalized scores at every lag. Taking magnitudes before averaging
    // would instead produce a spurious nonzero peak.
    let follower = &mut replays
        .last_mut()
        .unwrap()
        .quotes
        .as_mut()
        .unwrap()
        .follower;
    for (row, midpoint) in follower.iter_mut().zip(["200", "199", "201", "198"]) {
        row.midpoint = midpoint.into();
    }
    let report = evaluate_days(&plan, &replays).unwrap().comparison;
    for aggregate in report.observed_aggregate.unwrap() {
        assert_eq!(aggregate.max_absolute_mean, Some(0.0));
        assert!(aggregate.best_lags_ms.is_empty());
        assert_eq!(
            aggregate
                .lags
                .into_iter()
                .map(|row| (row.lag_ms, row.mean_signed_score))
                .collect::<Vec<_>>(),
            [
                (0, Some(0.0)),
                (10, Some(0.0)),
                (20, Some(0.0)),
                (30, Some(0.0))
            ]
        );
    }

    // Reverse the direction on day two for both assets. Identity pairing
    // now agrees and the shuffled pairing is negatively aligned.
    let btc = &mut replays.last_mut().unwrap().quotes.as_mut().unwrap().btc;
    for (row, midpoint) in btc.iter_mut().zip(["100", "99", "99", "101", "98"]) {
        row.midpoint = midpoint.into();
    }
    let report = evaluate_days(&plan, &replays).unwrap().comparison;
    let observed = report.observed_aggregate.as_ref().unwrap();
    let placebo = report.placebos.first().unwrap().aggregate.as_ref().unwrap();
    for ((observed, placebo), lag) in observed.iter().zip(placebo).zip([10, 30]) {
        assert_eq!(observed.best_lags_ms, [lag]);
        assert_eq!(placebo.best_lags_ms, [lag]);
        assert!((observed.max_absolute_mean.unwrap() - 1.0).abs() < 1e-14);
        assert!((placebo.max_absolute_mean.unwrap() - 1.0).abs() < 1e-14);
        for (observed, shuffled) in observed.lags.iter().zip(&placebo.lags) {
            assert_eq!(
                observed.mean_signed_score,
                shuffled.mean_signed_score.map(|x| -x)
            );
        }
    }

    replays.last_mut().unwrap().quotes = None;
    let report = evaluate_days(&plan, &replays).unwrap().comparison;
    for aggregate in report
        .observed_aggregate
        .as_ref()
        .unwrap()
        .iter()
        .chain(report.placebos.first().unwrap().aggregate.as_ref().unwrap())
    {
        assert_eq!(aggregate.max_absolute_mean, None);
        assert!(aggregate.best_lags_ms.is_empty());
        assert_eq!(aggregate.lags.len(), 4);
        assert!(
            aggregate
                .lags
                .iter()
                .all(|row| row.mean_signed_score.is_none())
        );
    }
}

#[test]
fn aggregate_schema_rejects_unknown_statistic_and_report_fields() {
    use glitch_lab::lead_lag::blocked::{
        AggregateStatistic, BlockDeclaration, DayReport, evaluate_days,
    };

    let (mut plan, replays) = day_fixture();
    assert!(
        evaluate_days(&plan, &replays)
            .unwrap()
            .comparison
            .observed_aggregate
            .is_none()
    );
    plan.comparison.aggregate_statistic = Some(AggregateStatistic::MaxAbsoluteMeanSignedHyV1);
    let mut declaration = serde_json::to_value(&plan.comparison).unwrap();
    declaration
        .as_object_mut()
        .unwrap()
        .insert("aggregate_statistic".into(), json!("unknown"));
    assert!(serde_json::from_value::<BlockDeclaration>(declaration).is_err());
    let mut encoded = serde_json::to_value(evaluate_days(&plan, &replays).unwrap()).unwrap();
    assert!(serde_json::from_value::<DayReport>(encoded.clone()).is_ok());
    encoded
        .pointer_mut("/comparison/observed_aggregate/0/lags/0")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    assert!(serde_json::from_value::<DayReport>(encoded).is_err());
}

#[test]
fn aggregate_retains_ties_and_withholds_grid_max_if_one_lag_is_unmeasured() {
    use glitch_lab::lead_lag::blocked::{AggregateStatistic, evaluate_blocks};

    let (mut plan, mut replays) = day_fixture();
    let later_bin = plan.comparison.blocks.last_mut().unwrap();
    later_bin.start_ms = 600_000;
    later_bin.end_ms = 1_199_999;
    let [first, later] = &mut replays;
    later.request = *later_bin;
    later.archive = first.archive.clone();
    let later_quotes = later.quotes.as_mut().unwrap();
    for quote in later_quotes
        .btc
        .iter_mut()
        .chain(&mut later_quotes.follower)
    {
        quote.receipt_ms -= 85_800_000;
        quote.source_ms -= 85_800_000;
    }

    // One BTC increment and one follower increment overlap at both lags.
    for replay in &mut replays {
        let quotes = replay.quotes.as_mut().unwrap();
        quotes.btc.truncate(2);
        quotes.btc.last_mut().unwrap().midpoint = "101".into();
        quotes.follower.truncate(2);
    }
    let comparison = &mut plan.comparison;
    comparison.aggregate_statistic = Some(AggregateStatistic::MaxAbsoluteMeanSignedHyV1);
    comparison.estimator.grid.lags_ms = vec![0, 10];

    let aggregate = evaluate_blocks(comparison, &replays)
        .unwrap()
        .observed_aggregate
        .unwrap();
    for clock in &aggregate {
        assert_eq!(clock.max_absolute_mean, Some(1.0));
        assert_eq!(clock.best_lags_ms, [0, 10]);
    }

    comparison.estimator.grid.lags_ms.push(599_999);
    let aggregate = evaluate_blocks(comparison, &replays)
        .unwrap()
        .observed_aggregate
        .unwrap();
    for clock in &aggregate {
        assert_eq!(clock.max_absolute_mean, None);
        assert!(clock.best_lags_ms.is_empty());
        assert_eq!(
            clock
                .lags
                .iter()
                .map(|row| row.mean_signed_score)
                .collect::<Vec<_>>(),
            [Some(1.0), Some(1.0), None]
        );
    }
}

#[test]
fn exhaustive_permutation_rank_counts_identity_ties_and_missing_maxima() {
    use glitch_lab::lead_lag::blocked::{AggregateStatistic, evaluate_days};

    let (mut plan, mut replays) = day_fixture();
    plan.comparison.aggregate_statistic =
        Some(AggregateStatistic::ExhaustiveMaxAbsoluteMeanSignedHyV1);
    let report = evaluate_days(&plan, &replays).unwrap().comparison;
    for rank in report.permutation_rank.unwrap() {
        assert_eq!(rank.total_orders, 2);
        assert_eq!(rank.measured_orders, 2);
        assert_eq!(rank.at_least_observed, Some(2));
    }

    // Reverse the sign of both assets in the second day.
    let quotes = replays.last_mut().unwrap().quotes.as_mut().unwrap();
    for (row, midpoint) in quotes.btc.iter_mut().zip(["100", "99", "99", "101", "98"]) {
        row.midpoint = midpoint.into();
    }
    for (row, midpoint) in quotes.follower.iter_mut().zip(["200", "199", "201", "198"]) {
        row.midpoint = midpoint.into();
    }
    // A one-sided maximum would rank the negative match lower. The
    // declared absolute statistic must count that match as a tie.
    let report = evaluate_days(&plan, &replays).unwrap().comparison;
    for rank in report.permutation_rank.unwrap() {
        assert_eq!(rank.at_least_observed, Some(2));
    }

    // Give each day a move in a different interval. Both observed pairs
    // align, while the shuffled pairs' nonzero increments never overlap.
    for (replay, changes) in replays.iter_mut().zip([[0, 1, 1, 1], [0, 0, 0, 1]]) {
        let quotes = replay.quotes.as_mut().unwrap();
        let [a, _, b, c, d] = quotes.btc.as_mut_slice() else {
            panic!("expected the fixture with a tied BTC timestamp");
        };
        for (row, change) in [a, b, c, d].into_iter().zip(changes) {
            row.midpoint = (100 + change).to_string();
        }
        for (row, change) in quotes.follower.iter_mut().zip(changes) {
            row.midpoint = (200 + change).to_string();
        }
    }
    let report = evaluate_days(&plan, &replays).unwrap().comparison;
    for rank in report.permutation_rank.as_ref().unwrap() {
        assert_eq!(rank.at_least_observed, Some(1));
    }
    let mut encoded = serde_json::to_value(report).unwrap();
    encoded
        .pointer_mut("/permutation_rank/0")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), json!(true));
    assert!(serde_json::from_value::<glitch_lab::lead_lag::blocked::BlockReport>(encoded).is_err());

    replays.last_mut().unwrap().quotes = None;
    let report = evaluate_days(&plan, &replays).unwrap().comparison;
    for rank in report.permutation_rank.unwrap() {
        assert_eq!(rank.total_orders, 2);
        assert_eq!(rank.measured_orders, 0);
        assert_eq!(rank.at_least_observed, None);
    }
}

#[test]
fn exhaustive_permutation_rank_rejects_a_valid_but_incomplete_order_list() {
    use glitch_lab::lead_lag::{
        StudyError,
        blocked::{AggregateStatistic, evaluate_blocks},
    };

    let mut plan = blocked_declaration();
    let mut third = *plan.blocks.last().unwrap();
    third.start_ms += 600_000;
    third.end_ms += 600_000;
    plan.blocks.push(third);
    plan.follower_orders = vec![vec![1, 0, 2]];
    plan.aggregate_statistic = Some(AggregateStatistic::ExhaustiveMaxAbsoluteMeanSignedHyV1);
    assert!(matches!(
        evaluate_blocks(&plan, &[]),
        Err(StudyError::IncompletePermutationCensus)
    ));
}
