#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::float_arithmetic
)]

use glitch_canon::sha256_hex;
use glitch_lab::bar_drift_study::{Config, Report, run};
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
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let provenance = dir.path().join("provenance");
    let path = dir.path().join("registry");
    let bytes = serde_json::to_vec(rows).unwrap();
    fs::write(&data, &bytes).unwrap();
    fs::write(&provenance, b"synthetic fixture").unwrap();
    let digest = sha256_hex(b"synthetic fixture");
    let record = serde_json::from_value(json!({
        "id": "synthetic", "content_sha256": sha256_hex(&bytes),
        "provenance_sha256": digest, "coverage_start_ms": 8 * BAR,
        "coverage_end_ms": 39 * BAR
    }))
    .unwrap();
    run(
        &path,
        40 * i64::try_from(BAR).unwrap(),
        &digest,
        &record,
        &(data, provenance),
        config(),
    )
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
