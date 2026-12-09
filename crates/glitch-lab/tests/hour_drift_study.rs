#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::float_arithmetic
)]

use std::fs;

use glitch_canon::sha256_hex;
use glitch_lab::hour_drift_study::{Config, Report, run};
use glitch_store::{Registry, Table};
use serde_json::{Value, json};

const HOUR: u64 = 3_600_000;
const KEY: &str = "synthetic_utc_hour_drift_v1";

fn config() -> Config {
    Config {
        groups: 2,
        initial_train_groups: 1,
        embargo_ms: HOUR,
    }
}

fn rows() -> Vec<Value> {
    (0..96)
        .map(|hour| {
            json!({
                "start_ms": hour * HOUR,
                "available_ms": (hour + 1) * HOUR,
                "log_return": if hour % 2 == 0 { 0.04 } else { -0.04 }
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
    fs::write(&provenance, b"synthetic hourly returns").unwrap();
    let digest = sha256_hex(b"synthetic hourly returns");
    let dataset = serde_json::from_value(json!({
        "id": "synthetic", "content_sha256": sha256_hex(&bytes),
        "provenance_sha256": digest, "coverage_start_ms": 0,
        "coverage_end_ms": 97 * HOUR
    }))
    .unwrap();
    run(
        &path,
        i64::try_from(97 * HOUR).unwrap(),
        &digest,
        &dataset,
        &(data, provenance),
        config(),
    )
    .unwrap();
    let registry = Registry::open_rw(&path).unwrap();
    let declarations = registry.records(Table::Runs).unwrap();
    let events = registry.records(Table::RunEvents).unwrap();
    (
        serde_json::from_str(&declarations[0].payload_json).unwrap(),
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
#[allow(clippy::disallowed_types)]
fn declares_both_signs_and_scores_the_same_hourly_labels_after_purge() {
    let mut data = rows();
    // This return becomes available at the first test decision. Purging
    // must keep its large value out of the estimator.
    data[47]["log_return"] = 4.0.into();
    let (declaration, events) = ledger(&data);
    let cells = declaration["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 2);
    assert_eq!(events.len(), 2);
    for ((cell, event), (trial, direction)) in cells
        .iter()
        .zip(&events)
        .zip([("utc_hour_positive", 1.0), ("utc_hour_negative", -1.0)])
    {
        assert_eq!(cell["config"]["trial"], trial);
        assert_eq!(cell["id"], event["cell_id"]);
        assert_eq!(event["live_execution_eligible"], false);
        let report = &event["outcome"]["metrics"][KEY];
        let _: Report = serde_json::from_value(report.clone()).unwrap();
        assert_eq!(report["trial"], trial);
        let fold = &report["folds"][0];
        assert_eq!(fold["cutoff_ms"], 48 * HOUR);
        assert_eq!(fold["train_rows"], 47);
        assert_eq!(fold["fit_through_ms"], 47 * HOUR);
        assert_eq!(fold["test_rows"], 48);
        assert_eq!(fold["result"]["baseline_brier"], 0.25);
        let expected = (1.0 / (1.0 + (direction * 0.04_f64).exp())).powi(2);
        assert!((fold["result"]["challenger_brier"].as_f64().unwrap() - expected).abs() < 1e-14);
    }
}

#[test]
fn rejects_and_ledgers_ineligible_rows_and_unseen_hours() {
    let mut late = rows();
    late[0]["available_ms"] = (HOUR + 1).into();
    let mut unknown = rows();
    unknown[0]["unknown"] = true.into();
    let mut unseen = rows();
    unseen.retain(|row| ![0, 24 * HOUR].contains(&row["start_ms"].as_u64().unwrap()));
    for (rows, message) in [
        (late, "invalid synthetic hour"),
        (unknown, "unknown field"),
        (unseen, "no training observations"),
    ] {
        let (_, events) = ledger(&rows);
        assert_eq!(events.len(), 2);
        for event in events {
            assert_eq!(event["outcome"]["status"], "untestable");
            assert!(
                event["outcome"]["reason"]
                    .as_str()
                    .unwrap()
                    .contains(message)
            );
        }
    }
}

#[test]
fn rejects_unknown_config_and_report_fields() {
    let mut config = serde_json::to_value(config()).unwrap();
    config["unknown"] = true.into();
    assert!(serde_json::from_value::<Config>(config).is_err());
    let (_, events) = ledger(&rows());
    let mut report = events[0]["outcome"]["metrics"][KEY].clone();
    report["folds"][0]["unknown"] = true.into();
    assert!(serde_json::from_value::<Report>(report).is_err());
}
