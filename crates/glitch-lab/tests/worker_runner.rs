#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use glitch_canon::sha256_hex;
use glitch_lab::{
    DatasetCatalog, DatasetFiles, StudyError, WorkerCell, WorkerSplitter, declare_worker_study,
    run_worker_study,
};
use glitch_store::{Registry, Table};
use serde_json::{Value, json};

const WORKER: &str = r#"#!/usr/bin/env python3
import json
import os
import sys

request = json.load(sys.stdin)
assert request["version"] == 1
assert len(request["seed"]) == 64
assert request["cell"]["splitter"] == "chronological_3_1_1_v1"
assert [item["dataset_id"] for item in request["inputs"]] == ["a", "b"]
assert request["inputs"][0]["rows"] == [1, 2, 3, 4, 5]
assert request["inputs"][1]["rows"] == [10, 20, 30, 40, 50, 60, 70, 80, 90, 100]
assert [item["folds"][0]["test"] for item in request["inputs"]] == [
    [{"start": 4, "end": 5}], [{"start": 8, "end": 10}]
]
mode = request["cell"]["config"].get("mode")
if mode == "fail":
    sys.exit(7)
if mode == "malformed":
    print('{"status":"completed","metrics":{},"extra":true}')
else:
    print(json.dumps({"status": "completed", "metrics": {"pid": os.getpid()}}))
"#;

fn fixture(
    dir: &Path,
) -> (
    PathBuf,
    Registry,
    DatasetCatalog,
    BTreeMap<String, DatasetFiles>,
    WorkerCell,
) {
    let executable = dir.join("evaluate");
    fs::write(&executable, WORKER).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let registry = Registry::open_rw(&dir.join("registry")).unwrap();
    let mut catalog = DatasetCatalog::default();
    let mut files = BTreeMap::new();
    let mut datasets = Vec::new();
    for (id, input) in [
        ("a", "[1,2,3,4,5]"),
        ("b", "[10,20,30,40,50,60,70,80,90,100]"),
    ] {
        let path = dir.join(id);
        fs::write(&path, input).unwrap();
        let digest = sha256_hex(input.as_bytes());
        let record = serde_json::from_value(json!({
            "id": id, "content_sha256": digest, "provenance_sha256": digest,
            "coverage_start_ms": 10, "coverage_end_ms": 20,
        }))
        .unwrap();
        catalog.register(record, &path, &path).unwrap();
        datasets.push(catalog.get(id).unwrap().clone());
        files.insert(id.into(), (path.clone(), path));
    }
    let cell = WorkerCell {
        id: "pair".into(),
        datasets,
        splitter: WorkerSplitter::Chronological311V1,
        config: json!({}),
    };
    (executable, registry, catalog, files, cell)
}

#[test]
fn sends_both_verified_datasets_and_their_folds_to_a_child_process() {
    let dir = tempfile::tempdir().unwrap();
    let (executable, registry, catalog, files, cell) = fixture(dir.path());
    let study =
        declare_worker_study(&registry, 30, &sha256_hex(WORKER.as_bytes()), vec![cell]).unwrap();
    run_worker_study(&registry, study, &executable, &catalog, &files).unwrap();
    run_worker_study(&registry, study, &executable, &catalog, &files).unwrap();
    let events = registry.records(Table::RunEvents).unwrap();
    assert_eq!(events.len(), 2);
    let result: Value = serde_json::from_str(&events.last().unwrap().payload_json).unwrap();
    assert_eq!(result.get("live_execution_eligible"), Some(&json!(false)));
    assert_eq!(
        result.pointer("/outcome/status").and_then(Value::as_str),
        Some("completed")
    );
    assert_ne!(
        result
            .pointer("/outcome/metrics/pid")
            .and_then(Value::as_u64)
            .unwrap(),
        u64::from(std::process::id())
    );
}

#[test]
fn rejects_duplicate_binding_and_a_changed_secondary_dataset() {
    let dir = tempfile::tempdir().unwrap();
    let (executable, registry, catalog, files, cell) = fixture(dir.path());
    let digest = sha256_hex(WORKER.as_bytes());
    let mut duplicate = cell.clone();
    duplicate
        .datasets
        .push(cell.datasets.first().unwrap().clone());
    assert!(matches!(
        declare_worker_study(&registry, 30, &digest, vec![duplicate]),
        Err(StudyError::InvalidDatasetBindings(_))
    ));
    let study = declare_worker_study(&registry, 30, &digest, vec![cell]).unwrap();
    fs::write(&files.get("b").unwrap().0, b"[]").unwrap();
    assert!(
        matches!(run_worker_study(&registry, study, &executable, &catalog, &files),
        Err(StudyError::DatasetChanged { dataset_id }) if dataset_id == "b")
    );
    assert!(registry.records(Table::RunEvents).unwrap().is_empty());
}

#[test]
fn failed_worker_attempts_remain_retryable() {
    let dir = tempfile::tempdir().unwrap();
    let (executable, registry, catalog, files, mut cell) = fixture(dir.path());
    cell.config = json!({"mode": "fail"});
    let study =
        declare_worker_study(&registry, 30, &sha256_hex(WORKER.as_bytes()), vec![cell]).unwrap();
    for _ in 0..2 {
        assert!(
            matches!(run_worker_study(&registry, study, &executable, &catalog, &files),
            Err(StudyError::WorkerExit(status)) if status.code() == Some(7))
        );
    }
    let states: Vec<_> = registry
        .records(Table::RunEvents)
        .unwrap()
        .iter()
        .map(|row| {
            serde_json::from_str::<Value>(&row.payload_json)
                .unwrap()
                .get("state")
                .unwrap()
                .clone()
        })
        .collect();
    assert_eq!(
        states,
        [json!("started"), json!("aborted"), json!("started")]
    );
}

#[test]
fn rejects_malformed_worker_result() {
    let dir = tempfile::tempdir().unwrap();
    let (executable, registry, catalog, files, mut cell) = fixture(dir.path());
    cell.config = json!({"mode": "malformed"});
    let study =
        declare_worker_study(&registry, 30, &sha256_hex(WORKER.as_bytes()), vec![cell]).unwrap();
    assert!(matches!(
        run_worker_study(&registry, study, &executable, &catalog, &files),
        Err(StudyError::Json(_))
    ));
    assert_eq!(registry.records(Table::RunEvents).unwrap().len(), 1);
}

#[test]
fn rejects_inline_evaluator_for_a_worker_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let (_, registry, catalog, files, cell) = fixture(dir.path());
    let digest = sha256_hex(WORKER.as_bytes());
    let study = declare_worker_study(&registry, 30, &digest, vec![cell]).unwrap();
    assert!(matches!(
        glitch_lab::run_study(&registry, study, &digest, &catalog, &files, |_| {
            unreachable!("inline evaluator must not run a worker cell")
        }),
        Err(StudyError::EvaluatorKind)
    ));
    assert!(registry.records(Table::RunEvents).unwrap().is_empty());
}
