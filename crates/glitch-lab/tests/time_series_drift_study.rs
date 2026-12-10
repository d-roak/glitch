#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::float_arithmetic
)]

use glitch_canon::sha256_hex;
use glitch_lab::time_series_drift_study::{Config, DailyNullConfig, Report, run, run_daily_null};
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
    (60..78)
        .map(|index| {
            let time = index * BAR;
            let up = index % 2 == 0;
            let features = |bars: u64| {
                json!({

                        "start_ms": time - bars * BAR,
                        "end_ms": time,
                        "available_ms": time,
                        "log_return": if up { 0.02 } else { -0.02 }
                })
            };
            json!({
                "decision_ms": time, "label_available_ms": time + BAR, "up": up,
                "hour1": features(12), "hour4": features(48)
            })
        })
        .collect()
}

fn ledger(rows: &[Value]) -> (Value, Vec<Value>) {
    study_ledger(rows, None)
}

fn study_ledger(rows: &[Value], daily: Option<DailyNullConfig>) -> (Value, Vec<Value>) {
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
    if let Some(settings) = daily {
        run_daily_null(&path, declared_at, &digest, &record, &files, settings).unwrap();
    } else {
        run(&path, declared_at, &digest, &record, &files, config()).unwrap();
    }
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

const KEY: &str = "synthetic_time_series_drift_v1";

#[test]
#[allow(clippy::disallowed_types)]
fn declares_both_signs_for_both_horizons_and_scores_purged_folds() {
    let (declaration, events) = ledger(&rows());
    let cells = declaration["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 4);
    assert_eq!(events.len(), 4);
    for (index, (cell, event)) in cells.iter().zip(&events).enumerate() {
        assert_eq!(cell["id"], event["cell_id"]);
        assert_eq!(event["live_execution_eligible"], false);
        let report = &event["outcome"]["metrics"][KEY];
        let _: Report = serde_json::from_value(report.clone()).unwrap();
        assert_eq!(report["trial"], cell["config"]["trial"]);
        let folds = report["folds"].as_array().unwrap();
        for (fold, train_rows) in folds.iter().zip([5_u32, 11]) {
            assert_eq!(fold["train_rows"], train_rows);
            assert_eq!(fold["test_rows"], 6);
            let cutoff_ms = u64::from(61 + train_rows) * BAR;
            assert_eq!(fold["cutoff_ms"], cutoff_ms);
            assert_eq!(fold["scale_through_ms"], cutoff_ms - 2 * BAR);
            assert_eq!(fold["result"]["baseline_brier"], 0.25);
            let sigma = 0.02_f64 * (f64::from(train_rows + 1) / f64::from(train_rows)).sqrt();
            assert!((fold["sigma"].as_f64().unwrap() - sigma).abs() < 1e-14);
            let direction = if index % 2 == 0 { 1.0 } else { -1.0 };
            let expected = (1.0 / (1.0 + (direction * 0.02 / sigma).exp())).powi(2);
            assert!(
                (fold["result"]["challenger_brier"].as_f64().unwrap() - expected).abs() < 1e-14
            );
        }
        assert_eq!(folds.len(), 2);
    }
}

#[test]
fn ledgers_invalid_windows_and_degenerate_scales() {
    let mut data = rows();
    data[6]["hour1"]["available_ms"] = (67 * BAR).into();
    for row in &mut data[..5] {
        row["hour4"]["log_return"] = 0.0.into();
    }
    let (_, events) = ledger(&data);
    assert_eq!(events.len(), 4);
    for (index, event) in events.iter().enumerate() {
        assert_eq!(event["outcome"]["status"], "untestable");
        let reason = event["outcome"]["reason"].as_str().unwrap();
        assert!(reason.contains("fold 1"));
        assert!(reason.contains(if index < 2 {
            "observable return"
        } else {
            "positive finite"
        }));
    }
}

#[test]
fn rejects_unknown_fields_in_config_fixture_and_report() {
    let mut cfg = serde_json::to_value(config()).unwrap();
    cfg["unknown"] = true.into();
    assert!(serde_json::from_value::<Config>(cfg).is_err());
    let mut data = rows();
    let (_, events) = ledger(&data);
    let mut report = events[0]["outcome"]["metrics"][KEY].clone();
    report["folds"][0]["unknown"] = true.into();
    assert!(serde_json::from_value::<Report>(report).is_err());
    data[0]["unknown"] = true.into();
    let (_, events) = ledger(&data);
    assert_eq!(events.len(), 4);
    assert!(
        events
            .iter()
            .all(|event| event["outcome"]["status"] == "untestable")
    );
}

const DAILY_KEY: &str = "synthetic_time_series_drift_daily_null_v1";

fn daily_config() -> DailyNullConfig {
    DailyNullConfig {
        split: Config {
            groups: 2,
            initial_train_groups: 1,
            embargo_ms: BAR,
        },
        seed: 98,
        alpha_ppm: 50_000,
    }
}

fn daily_rows() -> Vec<Value> {
    (576..1728)
        .map(|index| {
            let time = index * BAR;
            let up = (index / 288) % 2 == 0;
            let window = |bars: u64| {
                json!({
                    "start_ms": time - bars * BAR, "end_ms": time,
                    "available_ms": time, "log_return": if up { 0.02 } else { -0.02 }
                })
            };
            json!({
                "decision_ms": time, "label_available_ms": time + BAR, "up": up,
                "hour1": window(12), "hour4": window(48)
            })
        })
        .collect()
}

#[test]
#[allow(clippy::disallowed_types)]
fn daily_null_ledgers_every_signed_trial_and_replays_its_gain() {
    let data = daily_rows();
    let (declaration, events) = study_ledger(&data, Some(daily_config()));
    let (_, replay) = study_ledger(&data, Some(daily_config()));
    assert_eq!(events, replay);
    let cells = declaration["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 4);
    assert_eq!(events.len(), 4);
    for (index, (cell, event)) in cells.iter().zip(&events).enumerate() {
        assert_eq!(cell["id"], event["cell_id"]);
        assert_eq!(
            cell["config"]["daily_null"],
            json!({
                "seed": 98, "alpha_ppm": 50_000, "draws": 1000
            })
        );
        let report = &event["outcome"]["metrics"][DAILY_KEY];
        let _: Report = serde_json::from_value(report.clone()).unwrap();
        let fold = &report["folds"][0];
        let null = &fold["daily_null"];
        assert_eq!(fold["test_rows"], 576);
        assert_eq!(fold["train_rows"], 575);
        assert_eq!(null["plan"]["trial_id"], cell["id"]);
        assert_eq!(null["p_denominator"], 1001);
        let observed = null["observed_gain"].as_f64().unwrap();
        let expected =
            (0.25 - fold["result"]["challenger_brier"].as_f64().unwrap()) * 1_000_000_000.0;
        assert!((observed - expected.round()).abs() < 0.5);
        assert_eq!(observed.is_sign_positive(), index % 2 == 0);
    }
}

#[test]
fn daily_null_ledgers_discontinuous_test_days() {
    let mut data = daily_rows();
    data.remove(950);
    data.remove(950);
    let (_, events) = study_ledger(&data, Some(daily_config()));
    assert_eq!(events.len(), 4);
    for event in events {
        assert_eq!(event["outcome"]["status"], "untestable");
        let reason = event["outcome"]["reason"].as_str().unwrap();
        assert!(reason.contains("fold 1"));
        assert!(reason.contains("complete aligned UTC days"));
    }
}
