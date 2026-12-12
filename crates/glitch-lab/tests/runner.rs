#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use glitch_canon::{manifest::BuildManifest, sha256_hex};
use glitch_lab::code_manifest::BUILD_MANIFEST_SHA256;
use glitch_lab::{Cell, DatasetCatalog, DatasetFiles, Outcome, declare_study, run_study};
use glitch_store::{ArtifactStore, Registry, Table};
use serde_json::{Value, json};

const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const CHILD_DIR: &str = "GLITCH_RUNNER_KILL_TEST_DIR";
const CONTENDER_DIR: &str = "GLITCH_RUNNER_CONTENDER_TEST_DIR";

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
fn freezes_the_embedded_manifest_and_every_addressed_source() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, cells) = fixture(dir.path());
    let registry = Registry::open_rw(&dir.path().join("registry")).unwrap();
    declare_study(&registry, 30, HASH, &cells).unwrap();
    let row = registry.get(Table::Runs, 1).unwrap().unwrap();
    let declaration: Value = serde_json::from_str(&row.payload_json).unwrap();
    let recorded = declaration
        .get("code_manifest_sha256")
        .and_then(Value::as_str);
    assert_eq!(recorded, Some(BUILD_MANIFEST_SHA256));
    assert_ne!(recorded, Some(HASH));
    let artifacts = ArtifactStore::new(dir.path().join("artifacts"));
    let bytes = artifacts.get(BUILD_MANIFEST_SHA256).unwrap();
    assert_eq!(sha256_hex(&bytes), BUILD_MANIFEST_SHA256);
    let manifest: BuildManifest = serde_json::from_slice(&bytes).unwrap();
    for path in [
        "crates/glitch-lab/src/runner.rs",
        "crates/glitch-py/src/study.rs",
        "crates/glitch-engine/src/lib.rs",
        "python/src/glitch/techniques/__init__.py",
        "python/src/glitch/techniques/_inputs.py",
        "python/src/glitch/techniques/breakout.py",
    ] {
        assert!(manifest.files.contains_key(path), "{path}");
    }
    assert!(
        !manifest
            .files
            .contains_key("crates/glitch-exec-hl/src/lib.rs")
    );
    for hash in manifest.files.values() {
        assert_eq!(sha256_hex(&artifacts.get(hash).unwrap()), *hash);
    }
}

#[test]
fn rejects_a_different_build_before_appending_attempts() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _, cells) = fixture(dir.path());
    let registry = Registry::open_rw(&dir.path().join("registry")).unwrap();
    let id = declare_study(&registry, 30, HASH, &cells).unwrap();
    let row = registry.get(Table::Runs, id).unwrap().unwrap();
    let mut declaration: Value = serde_json::from_str(&row.payload_json).unwrap();
    *declaration.get_mut("code_manifest_sha256").unwrap() = json!("0".repeat(64));
    let mismatched = registry.append(Table::Runs, 30, &declaration).unwrap();
    assert!(matches!(
        run_study(
            &registry,
            mismatched,
            HASH,
            &catalog,
            &Default::default(),
            |_| { unreachable!("mismatched build reached the evaluator") }
        ),
        Err(glitch_lab::StudyError::BuildManifestMismatch)
    ));
    assert!(registry.records(Table::RunEvents).unwrap().is_empty());
}

#[test]
fn rejects_duplicate_cells_and_retains_missing_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _, mut cells) = fixture(dir.path());
    let registry = Registry::open_rw(&dir.path().join("registry")).unwrap();
    cells.push(cells.first().unwrap().clone());
    assert!(declare_study(&registry, 30, HASH, &cells).is_err());
    assert!(registry.records(Table::Runs).unwrap().is_empty());
    cells.pop().unwrap();
    let study = declare_study(&registry, 30, HASH, &cells).unwrap();
    run_study(
        &registry,
        study,
        HASH,
        &catalog,
        &Default::default(),
        |_| unreachable!("missing bytes reached the evaluator"),
    )
    .unwrap();
    let events = export(&registry);
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|event| {
        event.pointer("/outcome/status").and_then(Value::as_str) == Some("unavailable")
    }));
}

#[test]
fn rejects_content_or_provenance_drift_in_a_later_cell_before_writing() {
    for changed_file in ["content", "provenance"] {
        let dir = tempfile::tempdir().unwrap();
        let (mut catalog, paths, mut cells) = fixture(dir.path());
        let content = dir.path().join("content");
        let provenance = dir.path().join("provenance");
        fs::write(&content, b"abc").unwrap();
        fs::write(&provenance, b"abc").unwrap();
        let later = serde_json::from_value(json!({
            "id": "eth", "content_sha256": HASH, "provenance_sha256": HASH,
            "coverage_start_ms": 10, "coverage_end_ms": 20
        }))
        .unwrap();
        catalog.register(later, &content, &provenance).unwrap();
        cells.last_mut().unwrap().dataset = catalog.get("eth").unwrap().clone();
        let registry = Registry::open_rw(&dir.path().join("registry")).unwrap();
        let study = declare_study(&registry, 30, HASH, &cells).unwrap();
        let before = registry.records(Table::Runs).unwrap();
        fs::write(dir.path().join(changed_file), b"abd").unwrap();
        let bindings = [("btc".into(), paths), ("eth".into(), (content, provenance))].into();
        assert!(matches!(
            run_study(&registry, study, HASH, &catalog, &bindings, |_| {
                unreachable!("evaluation started before all datasets were checked")
            }),
            Err(glitch_lab::StudyError::DatasetChanged { dataset_id }) if dataset_id == "eth"
        ));
        assert_eq!(registry.records(Table::Runs).unwrap(), before);
        assert!(registry.records(Table::RunEvents).unwrap().is_empty());
    }
}

fn payloads(registry: &Registry) -> Vec<Value> {
    registry
        .records(Table::RunEvents)
        .unwrap()
        .iter()
        .map(|row| serde_json::from_str(&row.payload_json).unwrap())
        .collect()
}

fn export(registry: &Registry) -> Vec<Value> {
    payloads(registry)
        .into_iter()
        .filter(|event| event.get("kind").and_then(Value::as_str) == Some("study_cell_v1"))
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
fn competing_runner_fixture() {
    let Some(dir) = std::env::var_os(CONTENDER_DIR) else {
        return;
    };
    let registry = Registry::open_rw(&Path::new(&dir).join("interrupted")).unwrap();
    if let Err(error) = run_study(
        &registry,
        1,
        HASH,
        &DatasetCatalog::default(),
        &Default::default(),
        |_| unreachable!("competing evaluator ran"),
    ) {
        eprintln!("{error}");
        std::process::exit(1);
    }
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
    let contender = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "competing_runner_fixture", "--nocapture"])
        .env(CONTENDER_DIR, dir.path())
        .output()
        .unwrap();
    if child.try_wait().unwrap().is_none() {
        child.kill().unwrap();
    }
    child.wait().unwrap();
    assert!(dir.path().join("ready").exists());
    assert_eq!(contender.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&contender.stderr).contains("registry writer is locked"));

    let (catalog, paths, cells) = fixture(dir.path());
    let bindings = [("btc".into(), paths)].into();
    let resumed = Registry::open_rw(&dir.path().join("interrupted")).unwrap();
    let checkpoint = resumed.records(Table::RunEvents).unwrap();
    assert_eq!(checkpoint.len(), 3);
    assert!(matches!(
        run_study(&resumed, 1, &"0".repeat(64), &catalog, &bindings, |_| {
            unreachable!("stale evaluator ran")
        }),
        Err(glitch_lab::StudyError::EvaluatorMismatch)
    ));
    assert_eq!(resumed.records(Table::RunEvents).unwrap(), checkpoint);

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
    assert!(rows.starts_with(&checkpoint));
    let canonical_outcomes = |registry: &Registry| -> Vec<_> {
        registry
            .records(Table::RunEvents)
            .unwrap()
            .into_iter()
            .filter_map(|row| {
                let payload: Value = serde_json::from_str(&row.payload_json).unwrap();
                (payload.get("kind").and_then(Value::as_str) == Some("study_cell_v1"))
                    .then_some(row.payload_json)
            })
            .collect()
    };
    assert_eq!(canonical_outcomes(&resumed), canonical_outcomes(&clean));
    let attempts: Vec<_> = payloads(&resumed)
        .into_iter()
        .filter(|event| {
            event.get("kind").and_then(Value::as_str) == Some("study_cell_attempt_v1")
                && event.get("cell_id").and_then(Value::as_str) == Some("second")
        })
        .map(|event| {
            (
                event.get("state").unwrap().clone(),
                event.get("attempt").unwrap().clone(),
            )
        })
        .collect();
    assert_eq!(
        attempts,
        vec![
            (json!("started"), json!(1)),
            (json!("aborted"), json!(1)),
            (json!("started"), json!(2))
        ]
    );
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
    run_study(&registry, study, HASH, &catalog, &paths, |_| {
        let before = payloads(&registry);
        let conflict = run_study(&second_writer, study, HASH, &catalog, &paths, |_| {
            unreachable!("competing evaluator ran");
        });
        let error = conflict.unwrap_err().to_string();
        assert!(error.contains("locked"), "{error}");
        assert_eq!(payloads(&registry), before);
        evaluate(())
    })
    .unwrap();
    assert_eq!(export(&registry).len(), 3);
}

#[test]
#[allow(clippy::indexing_slicing)]
fn persists_versioned_engine_metrics_and_period_returns() {
    use glitch_engine::contract::EngineResult;
    use glitch_stats::metrics::{MetricContext, MetricRegistry};

    let dir = tempfile::tempdir().unwrap();
    let (catalog, paths, mut cells) = fixture(dir.path());
    cells.truncate(1);
    let providers = MetricRegistry::baseline();
    let specs = providers.specs();
    cells.first_mut().unwrap().config = json!({"providers": specs, "equity_unit": "USDC"});
    let registry = Registry::open_rw(&dir.path().join("registry")).unwrap();
    let study = declare_study(&registry, 30, HASH, &cells).unwrap();
    let result = EngineResult::from_json(
        br#"{
        "spec":{"engine":"candle_perp_v1","costs":{"fee_bps_taker":"10","slippage_bps":"0",
            "funding_policy":"credit_and_debit","taker_delay_ms":0,"regime_tag":null},
            "terminal_policy":"last_covered_open_after_boundary_funding_no_new_entry",
            "reconciliation_tolerance":"0","seed":null},
        "ledger":{"equity":[{"effective_ms":10,"equity":"100"},{"effective_ms":20,"equity":"100"}],
            "events":[],"censored_positions":[]},
        "reconciliation":{"tolerance":"0","equity_change":"0","ledger_change":"0"}
    }"#,
    )
    .unwrap();
    run_study(
        &registry,
        study,
        HASH,
        &catalog,
        &[("btc".into(), paths)].into(),
        |input| {
            let specs =
                serde_json::from_value::<Vec<_>>(input.cell.config["providers"].clone()).unwrap();
            let context = MetricContext {
                equity_unit: input.cell.config["equity_unit"].as_str().unwrap(),
            };
            Outcome::from_engine_result(&providers, &specs, &result, &context).unwrap()
        },
    )
    .unwrap();
    let events = export(&registry);
    let event = events.first().unwrap();
    assert_eq!(event["live_execution_eligible"], false);
    let metrics = &event["outcome"]["metrics"]["engine_metrics_v1"];
    assert_eq!(
        metrics["period_returns_provider"],
        json!({"name":"period_returns","version":1})
    );
    assert_eq!(
        metrics["period_returns"],
        json!([{"start_ms":10,"end_ms":20,"value":"0"}])
    );
    let rows = metrics["metrics"].as_array().unwrap();
    assert!(rows.iter().any(
        |row| row["provider"] == json!({"name":"pnl_net","version":1})
            && row["metric"]["name"] == "pnl_net"
            && row["metric"]["value"] == "0"
    ));
}

#[test]
fn resumes_legacy_checkpoints_and_rejects_malformed_attempt_history() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, paths, cells) = fixture(dir.path());
    let bindings = [("btc".into(), paths)].into();
    let old = Registry::open_rw(&dir.path().join("original")).unwrap();
    let study = declare_study(&old, 30, HASH, &cells).unwrap();
    let evaluate = |_| Outcome::Untestable {
        reason: "fixture".into(),
    };
    run_study(&old, study, HASH, &catalog, &bindings, |_| evaluate(())).unwrap();

    let resumed = Registry::open_rw(&dir.path().join("resumed")).unwrap();
    let resumed_id = declare_study(&resumed, 30, HASH, &cells).unwrap();
    let outcomes = export(&old);
    resumed
        .append(Table::RunEvents, 30, outcomes.first().unwrap())
        .unwrap();
    let legacy = resumed.records(Table::RunEvents).unwrap();
    run_study(&resumed, resumed_id, HASH, &catalog, &bindings, |input| {
        assert_ne!(input.cell.id, "first");
        evaluate(())
    })
    .unwrap();
    assert!(
        resumed
            .records(Table::RunEvents)
            .unwrap()
            .starts_with(&legacy)
    );
    assert_eq!(export(&resumed), outcomes);

    let invalid = Registry::open_rw(&dir.path().join("invalid")).unwrap();
    let invalid_id = declare_study(&invalid, 30, HASH, &cells).unwrap();
    let mut event = payloads(&old).into_iter().next().unwrap();
    *event.get_mut("attempt").unwrap() = json!(2);
    let id = invalid.append(Table::RunEvents, 30, &event).unwrap();
    assert!(matches!(
        run_study(&invalid, invalid_id, HASH, &catalog, &bindings, |_| {
            unreachable!("invalid history reached evaluator")
        }),
        Err(glitch_lab::StudyError::InvalidCheckpoint(row)) if row == id
    ));
    assert_eq!(payloads(&invalid), vec![event]);
}

#[test]
fn lab_invariants_fresh_studies_have_identical_canonical_rows() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, paths, cells) = fixture(dir.path());
    let bindings = [("btc".into(), paths)].into();
    let run = |name| {
        let registry = Registry::open_rw(&dir.path().join(name)).unwrap();
        let study = declare_study(&registry, 30, HASH, &cells).unwrap();
        let mut steps = 0;
        run_study(&registry, study, HASH, &catalog, &bindings, |input| {
            assert_eq!(input.data, b"abc");
            steps += 1;
            Outcome::Completed {
                metrics: [
                    ("seed".into(), json!(input.seed)),
                    ("result".into(), json!("0")),
                ]
                .into(),
            }
        })
        .unwrap();
        assert_eq!(steps, cells.len());
        assert_eq!(export(&registry).len(), cells.len());
        registry.verify().unwrap();
        [Table::Runs, Table::RunEvents].map(|table| registry.records(table).unwrap())
    };
    assert_eq!(run("first.sqlite3"), run("second.sqlite3"));
}

#[test]
fn splitter_planning_errors_are_retained_in_the_trial_ledger() {
    use glitch_lab::splitter::NamedSplitter;

    let dir = tempfile::tempdir().unwrap();
    let (catalog, paths, mut cells) = fixture(dir.path());
    cells.truncate(1);
    let cell = cells.first_mut().unwrap();
    cell.config = json!({"splitter": "unknown_fixture_splitter"});
    let registry = Registry::open_rw(&dir.path().join("registry")).unwrap();
    let study = declare_study(&registry, 30, HASH, &cells).unwrap();
    run_study(
        &registry,
        study,
        HASH,
        &catalog,
        &[("btc".into(), paths)].into(),
        |input| {
            let splitter = input
                .cell
                .config
                .get("splitter")
                .and_then(Value::as_str)
                .unwrap();
            Outcome::from(NamedSplitter::resolve(splitter, None).unwrap_err())
        },
    )
    .unwrap();
    let events = export(&registry);
    assert_eq!(events.len(), 1);
    assert_eq!(
        events.first().unwrap().get("outcome"),
        Some(
            &json!({"status": "untestable", "reason": "unavailable splitter: unknown_fixture_splitter"})
        )
    );
}
