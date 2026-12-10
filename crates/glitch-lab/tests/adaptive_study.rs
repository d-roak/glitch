#![allow(
    clippy::disallowed_types,
    clippy::unwrap_used,
    clippy::indexing_slicing
)]

use glitch_canon::sha256_hex;
use glitch_lab::adaptive_study::{StudyInput, run_archived, run_synthetic};
use glitch_stats::{
    adaptive_replay::Learner,
    adaptive_scoring::Report,
    adaptive_trials::{ArchivedDeclaration, Declaration},
    scoring::LabelSource,
};
use glitch_store::{Registry, Table};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Parameters {
    fail: bool,
}

struct FixtureLearner(bool);

impl Learner<bool, bool> for FixtureLearner {
    type Prediction = f64;
    type Error = &'static str;

    fn predict(&self, feature: &bool) -> Result<f64, Self::Error> {
        if *feature {
            return Err("invalid fixture feature");
        }
        Ok(if self.0 { 0.75 } else { 0.25 })
    }

    fn update(&mut self, _: &bool, outcome: &bool) -> Result<(), Self::Error> {
        self.0 = *outcome;
        Ok(())
    }
}

fn declaration() -> Declaration<Parameters> {
    serde_json::from_value(json!({
        "scoring": {"cutoff_ms": 8, "base_rate": 0.5, "base_rate_known_at_ms": 0, "bins": 2},
        "trials": [
            {"id": "valid", "parameters": {"fail": false}},
            {"id": "invalid", "parameters": {"fail": true}}
        ]
    }))
    .unwrap()
}

fn rows() -> Value {
    json!([
        {"decision_ms": 1, "feature": false, "released": {"at_ms": 3, "outcome": true}},
        {"decision_ms": 3, "feature": false, "released": {"at_ms": 5, "outcome": false}},
        {"decision_ms": 4, "feature": false, "released": {"at_ms": 8, "outcome": true}}
    ])
}

fn with_input(rows: &Value, test: impl FnOnce(StudyInput<'_>)) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let provenance = dir.path().join("provenance");
    let bytes = serde_json::to_vec(rows).unwrap();
    fs::write(&data, &bytes).unwrap();
    fs::write(&provenance, b"synthetic fixture").unwrap();
    let digest = sha256_hex(b"synthetic fixture");
    let dataset = serde_json::from_value(json!({
        "id": "synthetic", "content_sha256": sha256_hex(&bytes),
        "provenance_sha256": digest, "coverage_start_ms": 1, "coverage_end_ms": 10
    }))
    .unwrap();
    test(StudyInput {
        registry_path: &dir.path().join("registry"),
        declared_at_ms: 20,
        evaluator_sha256: &digest,
        dataset: &dataset,
        files: &(data, provenance),
    });
}

fn build(parameters: &Parameters) -> Result<FixtureLearner, &'static str> {
    if parameters.fail {
        return Err("invalid fixture parameters");
    }
    Ok(FixtureLearner(false))
}

#[test]
fn freezes_inputs_and_accounts_for_every_variant_before_scoring() {
    with_input(&rows(), |input| {
        let path = input.registry_path;
        let events = run_synthetic(input, declaration(), build).unwrap();
        let registry = Registry::open_rw(path).unwrap();
        let declared = registry.records(Table::Runs).unwrap();
        let frozen: Value = serde_json::from_str(&declared[0].payload_json).unwrap();
        assert_eq!(frozen["evaluator_sha256"], sha256_hex(b"synthetic fixture"));
        let events: Vec<Value> = events
            .iter()
            .map(|event| serde_json::from_str(event).unwrap())
            .collect();
        assert_eq!(events.len(), 2);
        for (index, id) in ["valid", "invalid"].into_iter().enumerate() {
            let cell = &frozen["cells"][index];
            assert_eq!(cell["id"], id);
            assert_eq!(cell["dataset"]["id"], "synthetic");
            assert_eq!(cell["config"]["parameters"]["fail"], index == 1);
            assert_eq!(cell["config"]["scoring"]["cutoff_ms"], 8);
            assert_eq!(events[index]["cell_id"], id);
            assert_eq!(events[index]["live_execution_eligible"], false);
        }
        let metrics = &events[0]["outcome"]["metrics"]["synthetic_adaptive_v1"];
        let report: Report = serde_json::from_value(metrics.clone()).unwrap();
        assert_eq!(report.released_at_or_after_cutoff, 1);
        assert_eq!(report.scoring.row_count, 2);
        // The second prediction precedes the first release at the same timestamp.
        assert_eq!(report.scoring.model.brier.to_bits(), 0.3125_f64.to_bits());
        let mut malformed_report = metrics.clone();
        malformed_report["extra"] = true.into();
        assert!(serde_json::from_value::<Report>(malformed_report).is_err());
        assert_eq!(
            events[1]["outcome"],
            json!({
                "status": "untestable", "reason": "initialization failed: invalid fixture parameters"
            })
        );
    });
}

#[test]
fn rejects_duplicate_ids_before_creating_the_study() {
    with_input(&rows(), |input| {
        let path = input.registry_path;
        let mut declaration = declaration();
        declaration.trials[1].id = "valid".into();
        assert!(
            run_synthetic(input, declaration, |_| -> Result<FixtureLearner, &str> {
                unreachable!("invalid grid must never initialize a learner")
            })
            .is_err()
        );
        assert!(!path.exists());
    });
}

#[test]
fn retains_malformed_input_and_prediction_failures() {
    for (field, value, reason) in [
        ("extra", json!(false), "unknown field"),
        ("feature", json!(true), "prediction failed"),
        ("decision_ms", json!(0), "coverage"),
    ] {
        let mut rows = rows();
        rows[0][field] = value;
        with_input(&rows, |input| {
            let events = run_synthetic(input, declaration(), build).unwrap();
            assert_eq!(events.len(), 2);
            let event: Value = serde_json::from_str(&events[0]).unwrap();
            assert_eq!(event["outcome"]["status"], "untestable");
            assert!(
                event["outcome"]["reason"]
                    .as_str()
                    .unwrap()
                    .contains(reason)
            );
        });
    }
}

fn archived_rows() -> Value {
    json!([
        {
            "observation": {"decision_ms": 1, "feature": false, "released": {"at_ms": 4, "outcome": true}},
            "settles_at_ms": 2, "label_source": "hyperliquid_proxy", "market": null
        },
        {
            "observation": {"decision_ms": 3, "feature": false, "released": {"at_ms": 6, "outcome": false}},
            "settles_at_ms": 5, "label_source": "hyperliquid_proxy", "market": null
        },
        {
            "observation": {"decision_ms": 4, "feature": false, "released": null},
            "settles_at_ms": 9, "label_source": "hyperliquid_proxy", "market": null
        }
    ])
}

fn archived_declaration() -> ArchivedDeclaration<Parameters> {
    ArchivedDeclaration {
        label_source: LabelSource::HyperliquidProxy,
        census: declaration(),
    }
}

#[test]
fn freezes_archive_source_and_all_variants_before_initialization() {
    with_input(&archived_rows(), |input| {
        let path = input.registry_path;
        let events = run_archived(input, archived_declaration(), |parameters| {
            let registry = Registry::open_rw(path).unwrap();
            let runs = registry.records(Table::Runs).unwrap();
            let frozen: Value = serde_json::from_str(&runs[0].payload_json).unwrap();
            assert_eq!(frozen["cells"].as_array().unwrap().len(), 2);
            for (index, id) in ["valid", "invalid"].into_iter().enumerate() {
                let cell = &frozen["cells"][index];
                assert_eq!(cell["id"], id);
                assert_eq!(cell["config"]["label_source"], "hyperliquid_proxy");
                assert_eq!(cell["config"]["parameters"]["fail"], index == 1);
            }
            build(parameters)
        })
        .unwrap();
        let events: Vec<Value> = events
            .iter()
            .map(|event| serde_json::from_str(event).unwrap())
            .collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["cell_id"], "valid");
        assert_eq!(events[0]["live_execution_eligible"], false);
        let report: Report =
            serde_json::from_value(events[0]["outcome"]["metrics"]["archived_adaptive_v1"].clone())
                .unwrap();
        assert_eq!(report.scoring.label_source, LabelSource::HyperliquidProxy);
        assert_eq!(report.unresolved, 1);
        assert_eq!(report.scoring.row_count, 2);
        // Settlement precedes the second decision, but availability follows it.
        assert_eq!(report.scoring.model.brier.to_bits(), 0.3125_f64.to_bits());
        assert_eq!(events[1]["cell_id"], "invalid");
        assert_eq!(
            events[1]["outcome"]["reason"],
            "initialization failed: invalid fixture parameters"
        );
    });
}

#[test]
fn retains_archive_rejections_in_the_ledger() {
    for (row, field, value, reason) in [
        (2, "settles_at_ms", json!(10), "coverage"),
        (
            0,
            "label_source",
            json!("polymarket_settlement"),
            "label source",
        ),
        (0, "extra", json!(false), "unknown field"),
        (
            0,
            "observation",
            json!({
                "decision_ms": 1, "feature": false, "released": {"at_ms": 10, "outcome": true}
            }),
            "coverage",
        ),
    ] {
        let mut rows = archived_rows();
        rows[row][field] = value;
        with_input(&rows, |input| {
            let events = run_archived(input, archived_declaration(), build).unwrap();
            assert_eq!(events.len(), 2);
            let event: Value = serde_json::from_str(&events[0]).unwrap();
            assert_eq!(event["outcome"]["status"], "untestable");
            let actual = event["outcome"]["reason"].as_str().unwrap();
            assert!(actual.contains(reason), "{actual}");
        });
    }
}
