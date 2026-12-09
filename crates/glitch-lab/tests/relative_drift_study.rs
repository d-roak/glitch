#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::float_arithmetic
)]

use glitch_canon::sha256_hex;
use glitch_lab::relative_drift_study::{Config, Report, run};
use glitch_store::{Registry, Table};
use serde_json::{Value, json};
use std::fs;

const BAR: u64 = 300_000;

const KEY: &str = "synthetic_relative_drift_daily_null_v1";

fn config() -> Config {
    serde_json::from_value(json!({
        "target": "eth",
        "split": {"groups": 2, "initial_train_groups": 1, "embargo_ms": BAR},
        "seed": 98, "alpha_ppm": 50_000
    }))
    .unwrap()
}

fn rows() -> Vec<Value> {
    (576..1728)
        .map(|index| {
            let time = index * BAR;
            let up = (index / 288) % 2 == 0;
            let panel = |bars: u64| {
                let window = |log_return| {
                    json!({
                        "start_ms": time - bars * BAR, "end_ms": time,
                        "available_ms": time, "log_return": log_return
                    })
                };
                json!({"btc": window(0.0), "eth": window(if up { 0.3 } else { -0.3 }),
                       "sol": window(0.0)})
            };
            json!({
                "decision_ms": time, "label_available_ms": time + BAR, "up": up,
                "bar1": panel(1), "bar3": panel(3), "bar6": panel(6), "bar12": panel(12)
            })
        })
        .collect()
}

fn ledger(rows: &[Value]) -> (Value, Vec<Value>) {
    ledger_for(rows, "eth")
}

fn ledger_for(rows: &[Value], target: &str) -> (Value, Vec<Value>) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let provenance = dir.path().join("provenance");
    let path = dir.path().join("registry");
    let bytes = serde_json::to_vec(&json!({"target": target, "rows": rows})).unwrap();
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
    run(&path, declared_at, &digest, &record, &files, config()).unwrap();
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
#[allow(clippy::disallowed_types)]
fn declares_and_scores_every_signed_variant_against_the_same_labels() {
    let data = rows();
    let (declaration, events) = ledger(&data);
    assert_eq!(events, ledger(&data).1);
    let cells = declaration["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 8);
    assert_eq!(events.len(), 8);
    for (index, (cell, event)) in cells.iter().zip(&events).enumerate() {
        assert_eq!(event["cell_id"], cell["id"]);
        assert_eq!(event["live_execution_eligible"], false);
        assert_eq!(cell["config"]["target"], "eth");
        assert_eq!(
            cell["config"]["daily_null"],
            json!({
                "seed": 98, "alpha_ppm": 50_000, "draws": 1000
            })
        );
        let report = &event["outcome"]["metrics"][KEY];
        let _: Report = serde_json::from_value(report.clone()).unwrap();
        assert_eq!(report["trial"], cell["config"]["trial"]);
        assert_eq!(report["target"], "eth");
        let fold = &report["folds"][0];
        assert_eq!(fold["cutoff_ms"], 1152 * BAR);
        assert_eq!(fold["train_rows"], 575);
        assert_eq!(fold["test_rows"], 576);
        assert_eq!(fold["result"]["baseline_brier"], 0.25);
        let signed_logit: f64 = if index % 2 == 0 { 0.2 } else { -0.2 };
        let expected = (1.0 / (1.0 + signed_logit.exp())).powi(2);
        assert!((fold["result"]["challenger_brier"].as_f64().unwrap() - expected).abs() < 1e-14);
        let null = &fold["daily_null"];
        assert_eq!(null["plan"]["trial_id"], cell["id"]);
        assert_eq!(null["p_denominator"], 1001);
        let gain = ((0.25 - expected) * 1_000_000_000.0).round();
        assert!((null["observed_gain"].as_f64().unwrap() - gain).abs() < 0.5);
    }
}

#[test]
fn ledgers_late_and_out_of_coverage_peers_without_discarding_other_trials() {
    let mut data = rows();
    data[576]["bar3"]["sol"]["available_ms"] = (1153 * BAR).into();
    data[576]["bar6"]["btc"]["start_ms"] = 0.into();
    let (_, events) = ledger(&data);
    assert_eq!(events.len(), 8);
    for (index, event) in events.iter().enumerate() {
        let outcome = &event["outcome"];
        match index {
            2..=5 => {
                assert_eq!(outcome["status"], "untestable");
                let reason = outcome["reason"].as_str().unwrap();
                assert!(reason.contains("fold 1"));
                assert!(reason.contains(if index < 4 {
                    "available by decision"
                } else {
                    "out-of-coverage"
                }));
            }
            _ => assert_eq!(outcome["status"], "completed"),
        }
    }
}

#[test]
fn rejects_incomplete_days_and_unknown_fields() {
    let mut cfg = serde_json::to_value(config()).unwrap();
    cfg["unknown"] = true.into();
    assert!(serde_json::from_value::<Config>(cfg).is_err());
    let mut data = rows();
    let (_, events) = ledger(&data);
    let mut report = events[0]["outcome"]["metrics"][KEY].clone();
    report["folds"][0]["unknown"] = true.into();
    assert!(serde_json::from_value::<Report>(report).is_err());

    data[576]["bar1"]["eth"]["unknown"] = true.into();
    let (_, events) = ledger(&data);
    assert_eq!(events.len(), 8);
    for event in events {
        assert!(
            event["outcome"]["reason"]
                .as_str()
                .unwrap()
                .contains("unknown field")
        );
    }

    let mut data = rows();
    data.remove(950);
    data.remove(950);
    let (_, events) = ledger(&data);
    assert_eq!(events.len(), 8);
    for event in events {
        assert!(
            event["outcome"]["reason"]
                .as_str()
                .unwrap()
                .contains("complete aligned UTC days")
        );
    }
}

#[test]
fn rejects_a_different_fixture_label_asset_for_every_trial() {
    let (_, events) = ledger_for(&rows(), "btc");
    assert_eq!(events.len(), 8);
    for event in events {
        assert_eq!(event["outcome"]["status"], "untestable");
        assert_eq!(
            event["outcome"]["reason"],
            "fixture label target does not match the declaration"
        );
    }
}
