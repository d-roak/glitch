#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use glitch_lab::{Cell, DatasetCatalog, DatasetFiles, Outcome, declare_study, run_study};
use glitch_store::{Registry, Table};
use serde_json::{Value, json};

const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const CHILD_DIR: &str = "GLITCH_RUNNER_KILL_TEST_DIR";

fn fixture(dir: &Path) -> (DatasetCatalog, DatasetFiles, Vec<Cell>) {
    let source = dir.join("source");
    fs::write(&source, b"abc").unwrap();
    let dataset = serde_json::from_value(json!({
        "id": "btc", "content_sha256": HASH, "provenance_sha256": HASH,
        "coverage_start_ms": 10, "coverage_end_ms": 20
    }))
    .unwrap();
    let mut catalog = DatasetCatalog::default();
    catalog.register(dataset, &source, &source).unwrap();
    let cells = ["first", "second", "third"]
        .map(|id| Cell {
            id: id.into(),
            dataset: catalog.get("btc").unwrap().clone(),
            config: json!({"engine": "fixture_v1", "fees_bps": "7"}),
        })
        .to_vec();
    (catalog, (source.clone(), source), cells)
}

#[test]
fn rejects_duplicate_cells_and_retains_invalid_and_missing_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, paths, mut cells) = fixture(dir.path());
    let registry = Registry::open_rw(&dir.path().join("registry")).unwrap();
    cells.push(cells.first().unwrap().clone());
    assert!(declare_study(&registry, 30, HASH, &cells).is_err());
    assert!(registry.records(Table::Runs).unwrap().is_empty());
    cells.pop().unwrap();
    let study = declare_study(&registry, 30, HASH, &cells).unwrap();
    let mut bindings = [("btc".into(), paths.clone())].into();
    fs::write(&paths.0, b"corrupt").unwrap();
    run_study(&registry, study, HASH, &catalog, &bindings, |_| {
        unreachable!("invalid bytes reached the evaluator")
    })
    .unwrap();
    let events = export(&registry);
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(
        |event| event.pointer("/outcome/status").and_then(Value::as_str) == Some("untestable")
    ));
    assert!(events.iter().all(
        |event| event.pointer("/outcome/reason").and_then(Value::as_str)
            == Some("content_hash_mismatch")
    ));

    let study = declare_study(&registry, 31, HASH, &cells).unwrap();
    bindings.clear();
    run_study(&registry, study, HASH, &catalog, &bindings, |_| {
        unreachable!("missing bytes reached the evaluator")
    })
    .unwrap();
    let events = export(&registry);
    assert_eq!(events.len(), 6);
    assert!(events.iter().skip(3).all(|event| {
        event.pointer("/outcome/status").and_then(Value::as_str) == Some("unavailable")
    }));
}

fn export(registry: &Registry) -> Vec<Value> {
    registry
        .records(Table::RunEvents)
        .unwrap()
        .iter()
        .map(|row| serde_json::from_str(&row.payload_json).unwrap())
        .collect()
}

#[test]
fn interrupted_worker_fixture() {
    let Some(dir) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let dir = Path::new(&dir);
    let (catalog, paths, cells) = fixture(dir);
    let registry = Registry::open_rw(&dir.join("interrupted")).unwrap();
    let study = declare_study(&registry, 30, HASH, &cells).unwrap();
    run_study(
        &registry,
        study,
        HASH,
        &catalog,
        &[("btc".into(), paths)].into(),
        |input| {
            if input.cell.id == "second" {
                fs::write(dir.join("ready"), b"").unwrap();
                loop {
                    thread::park();
                }
            }
            Outcome::Completed {
                metrics: [("seed".into(), json!(input.seed))].into(),
            }
        },
    )
    .unwrap();
}

#[test]
fn killed_runner_resumes_to_identical_canonical_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "interrupted_worker_fixture"])
        .env(CHILD_DIR, dir.path())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !dir.path().join("ready").exists()
        && child.try_wait().unwrap().is_none()
        && Instant::now() < deadline
    {
        thread::sleep(Duration::from_millis(10));
    }
    if child.try_wait().unwrap().is_none() {
        child.kill().unwrap();
    }
    child.wait().unwrap();
    assert!(dir.path().join("ready").exists());

    let (catalog, paths, cells) = fixture(dir.path());
    let bindings = [("btc".into(), paths)].into();
    let resumed = Registry::open_rw(&dir.path().join("interrupted")).unwrap();
    let checkpoint = resumed.records(Table::RunEvents).unwrap();
    assert_eq!(checkpoint.len(), 1);
    let clean = Registry::open_rw(&dir.path().join("clean")).unwrap();
    let clean_id = declare_study(&clean, 30, HASH, &cells).unwrap();
    let evaluate = |input: glitch_lab::CellInput<'_>| {
        assert_eq!(input.data, b"abc");
        Outcome::Completed {
            metrics: [("seed".into(), json!(input.seed))].into(),
        }
    };
    run_study(&resumed, 1, HASH, &catalog, &bindings, |input| {
        assert_ne!(input.cell.id, "first");
        evaluate(input)
    })
    .unwrap();
    run_study(&clean, clean_id, HASH, &catalog, &bindings, evaluate).unwrap();
    let rows = resumed.records(Table::RunEvents).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.first(), checkpoint.first());
    assert_eq!(rows, clean.records(Table::RunEvents).unwrap());
    assert!(export(&resumed).iter().all(|event| {
        event
            .get("live_execution_eligible")
            .and_then(Value::as_bool)
            == Some(false)
    }));
}

#[test]
fn rejects_changed_evaluator_and_concurrent_append_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, paths, cells) = fixture(dir.path());
    let path = dir.path().join("registry");
    let registry = Registry::open_rw(&path).unwrap();
    let second_writer = Registry::open_rw(&path).unwrap();
    let study = declare_study(&registry, 30, HASH, &cells).unwrap();
    let paths = [("btc".into(), paths)].into();
    let wrong = "0".repeat(64);
    assert!(matches!(
        run_study(&registry, study, &wrong, &catalog, &paths, |_| {
            unreachable!("changed evaluator was accepted")
        }),
        Err(glitch_lab::StudyError::EvaluatorMismatch)
    ));
    let evaluate = |_| Outcome::Untestable {
        reason: "fixture".into(),
    };
    let conflict = run_study(&registry, study, HASH, &catalog, &paths, |_| {
        run_study(&second_writer, study, HASH, &catalog, &paths, |_| {
            evaluate(())
        })
        .unwrap();
        evaluate(())
    });
    assert!(matches!(
        conflict,
        Err(glitch_lab::StudyError::Registry(
            glitch_store::Error::ChangedTail
        ))
    ));
    assert_eq!(registry.records(Table::RunEvents).unwrap().len(), 3);
}
