#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::float_arithmetic
)]

use glitch_canon::sha256_hex;
use glitch_lab::bar_drift_study::{Config, DailyNullConfig, Report, run, run_daily_null};
use glitch_store::{Registry, Table};
use serde_json::{Value, json};
use std::fs;

const BAR: u64 = 300_000;

fn config() -> Config {
    serde_json::from_value(json!({
        "groups": 3, "initial_train_groups": 1, "embargo_ms": BAR
    }))
    .unwrap()
}

fn rows() -> Vec<Value> {
    (20..38)
        .map(|index| {
            let time = index * BAR;
            let up = index % 2 == 0;
            let features = |bars: u64| {
                json!({
                    "window": {
                        "start_ms": time - bars * BAR,
                        "end_ms": time,
                        "available_ms": time,
                        "log_return": if up { 0.02 } else { -0.02 }
                    },
                    "volume_available_ms": time,
                    "relative_volume": 1.0
                })
            };
            json!({
                "decision_ms": time, "label_available_ms": time + BAR, "up": up,
                "bar1": features(1), "bar3": features(3), "bar6": features(6), "bar12": features(12)
            })
        })
        .collect()
}

fn ledger(rows: &[Value]) -> (Value, Vec<Value>) {
    run_fixture(rows, false)
}

fn run_fixture(rows: &[Value], daily_null: bool) -> (Value, Vec<Value>) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let provenance = dir.path().join("provenance");
    let path = dir.path().join("registry");
    let bytes = serde_json::to_vec(rows).unwrap();
    fs::write(&data, &bytes).unwrap();
    fs::write(&provenance, b"synthetic fixture").unwrap();
    let digest = sha256_hex(b"synthetic fixture");
    let record: glitch_lab::DatasetRecord = serde_json::from_value(json!({
        "id": "synthetic", "content_sha256": sha256_hex(&bytes),
        "provenance_sha256": digest, "coverage_start_ms": 8 * BAR,
        "coverage_end_ms": rows.last().unwrap()["label_available_ms"].as_u64().unwrap() + BAR
    }))
    .unwrap();
    let declared_at = i64::try_from(record.coverage_ms().end).unwrap();
    let files = (data, provenance);
    if daily_null {
        run_daily_null(
            &path,
            declared_at,
            &digest,
            &record,
            &files,
            DailyNullConfig {
                split: config(),
                seed: 98,
                alpha_ppm: 50_000,
            },
        )
    } else {
        run(&path, declared_at, &digest, &record, &files, config())
    }
    .unwrap();
    let registry = Registry::open_rw(&path).unwrap();
    let declared = registry.records(Table::Runs).unwrap();
    let events = registry.records(Table::RunEvents).unwrap();
    (
        serde_json::from_str(&declared[0].payload_json).unwrap(),
        events
            .iter()
            .filter_map(|row| {
                let payload: Value = serde_json::from_str(&row.payload_json).unwrap();
                (payload["kind"] == "study_cell_v1").then_some(payload)
            })
            .collect(),
    )
}

#[test]
fn freezes_all_variants_and_scores_the_same_purged_rows() {
    let (declaration, events) = ledger(&rows());
    let cells = declaration["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 8);
    assert_eq!(events.len(), 8);
    for (index, (cell, event)) in cells.iter().zip(&events).enumerate() {
        assert_eq!(cell["id"], event["cell_id"]);
        assert_eq!(event["live_execution_eligible"], false);
        let report = &event["outcome"]["metrics"]["synthetic_bar_drift_v1"];
        let folds = report["folds"].as_array().unwrap();
        let _: Report = serde_json::from_value(report.clone()).unwrap();
        assert_eq!(folds.len(), 2);
        for (fold, train_rows) in folds.iter().zip([5, 11]) {
            assert_eq!(fold["train_rows"], train_rows);
            assert_eq!(fold["test_rows"], 6);
            assert_eq!(fold["result"]["baseline_brier"], 0.25);
            let brier = fold["result"]["challenger_brier"].as_f64().unwrap();
            if index % 2 == 0 {
                assert!(brier < 0.25);
            } else {
                assert_eq!(brier, 0.25);
            }
        }
    }
}

#[test]
fn retains_missing_windows_and_strictly_rejects_malformed_input() {
    let mut input = rows();
    input[7]["bar3"] = Value::Null;
    let (_, events) = ledger(&input);
    assert_eq!(events.len(), 8);
    for (index, event) in events.iter().enumerate() {
        assert_eq!(
            event["outcome"]["status"],
            if matches!(index, 2 | 3) {
                "untestable"
            } else {
                "completed"
            }
        );
    }
    input[0]["undeclared"] = true.into();
    let (_, events) = ledger(&input);
    assert!(
        events
            .iter()
            .all(|event| event["outcome"]["status"] == "untestable")
    );
    let mut cfg = serde_json::to_value(config()).unwrap();
    cfg["undeclared"] = true.into();
    assert!(serde_json::from_value::<Config>(cfg).is_err());
}

#[test]
fn rejects_future_volume_and_unknown_report_fields() {
    let mut input = rows();
    input[7]["bar6"]["volume_available_ms"] = (28 * BAR).into();
    let (_, events) = ledger(&input);
    for event in &events[4..6] {
        assert_eq!(event["outcome"]["status"], "untestable");
        let reason = event["outcome"]["reason"].as_str().unwrap();
        assert!(reason.contains("fold 1") && reason.contains("relative volume"));
    }
    let mut report = events[0]["outcome"]["metrics"]["synthetic_bar_drift_v1"].clone();
    assert!(serde_json::from_value::<Report>(report.clone()).is_ok());
    report["folds"][0]["result"]["unexpected"] = 0.into();
    assert!(serde_json::from_value::<Report>(report).is_err());
}

const BARS_PER_DAY: u64 = 288;

fn daily_rows() -> Vec<Value> {
    let templates = rows();
    (BARS_PER_DAY..7 * BARS_PER_DAY)
        .map(|index| {
            let time = index * BAR;
            let inverted = (index / BARS_PER_DAY).is_multiple_of(2);
            let mut row = templates[usize::from(inverted)].clone();
            row["decision_ms"] = time.into();
            row["label_available_ms"] = (time + BAR).into();
            for (key, bars) in [("bar1", 1), ("bar3", 3), ("bar6", 6), ("bar12", 12)] {
                row[key]["window"]["start_ms"] = (time - bars * BAR).into();
                row[key]["window"]["end_ms"] = time.into();
                row[key]["window"]["available_ms"] = time.into();
                row[key]["volume_available_ms"] = time.into();
            }
            row
        })
        .collect()
}

#[test]
#[allow(clippy::disallowed_types)] // Compare the quantized gain to its binary64 Brier score.
fn records_a_whole_day_null_for_each_signed_trial_and_fold() {
    let input = daily_rows();
    let (declaration, events) = run_fixture(&input, true);
    let cells = declaration["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 8);
    assert_eq!(events.len(), 8);
    for (index, (cell, event)) in cells.iter().zip(&events).enumerate() {
        assert_eq!(cell["id"], event["cell_id"]);
        assert_eq!(
            cell["config"]["daily_null"],
            json!({
                "seed": 98, "alpha_ppm": 50_000, "draws": 1_000
            })
        );
        let report = &event["outcome"]["metrics"]["synthetic_bar_drift_daily_null_v1"];
        let _: Report = serde_json::from_value(report.clone()).unwrap();
        let folds = report["folds"].as_array().unwrap();
        assert_eq!(folds.len(), 2);
        for fold in folds {
            let null = &fold["daily_null"];
            let gain = null["observed_gain"].as_i64().unwrap();
            let gains = null["null_gains"].as_array().unwrap();
            assert_eq!(null["plan"]["mode"], "whole_utc_days");
            assert_eq!(null["plan"]["first_bar_ms"], fold["cutoff_ms"]);
            assert_eq!(null["plan"]["seed"], 98);
            assert_eq!(null["plan"]["trial_id"], cell["id"]);
            assert_eq!(null["plan"]["score_unit"], "mean_brier_gain_billionths");
            assert_eq!(null["rows"], 576);
            assert_eq!(gains.len(), 1_000);
            assert_eq!(null["p_denominator"], 1_001);
            assert_eq!(
                null["p_numerator"],
                gains
                    .iter()
                    .filter(|sample| sample.as_i64().unwrap() >= gain)
                    .count()
                    + 1
            );
            let expected_gain = (0.25 - fold["result"]["challenger_brier"].as_f64().unwrap()) * 1e9;
            assert!((gain as f64 - expected_gain).abs() <= 0.5);
            if index % 2 == 0 {
                assert!(gain > 0);
                assert!(gains.iter().any(|sample| sample.as_i64().unwrap() < 0));
            } else {
                assert_eq!(gain, 0);
            }
            assert_eq!(null["reject_null"], false);
        }
    }
    let mut report = events[0]["outcome"]["metrics"]["synthetic_bar_drift_daily_null_v1"].clone();
    report["folds"][0]["daily_null"]["unknown"] = true.into();
    assert!(serde_json::from_value::<Report>(report).is_err());
}

#[test]
fn retains_all_trials_when_a_test_fold_has_a_cadence_gap() {
    let mut input = daily_rows();
    let index = 3 * usize::try_from(BARS_PER_DAY).unwrap() - 1;
    input.remove(index);
    let (_, events) = run_fixture(&input, true);
    assert_eq!(events.len(), 8);
    for event in events {
        assert_eq!(event["outcome"]["status"], "untestable");
        assert!(
            event["outcome"]["reason"]
                .as_str()
                .unwrap()
                .contains("complete aligned UTC days")
        );
    }

    assert!(
        serde_json::from_value::<DailyNullConfig>(json!({
            "split": config(), "seed": 98, "alpha_ppm": 50_000, "unknown": true
        }))
        .is_err()
    );
}
