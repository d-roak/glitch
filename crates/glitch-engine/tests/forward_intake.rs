#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use glitch_canon::{PyJson, Strict, sha256_hex};
use glitch_engine::forward::inspect_study;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

// Generated offline by quant.observe._declaration for mainnet at START.
const DECLARATION: &[u8] = include_bytes!("fixtures/forward-declaration.json");
const START: i64 = 7_200_123_456;
const HOUR: i64 = 3_600_000;

fn source(study: &Path) -> PathBuf {
    study.join("source")
}

fn source_bytes(name: &str) -> String {
    format!("# synthetic source for {name}\n")
}

fn declaration() -> Vec<u8> {
    let mut row: Value = serde_json::from_slice(DECLARATION).unwrap();
    let hashes = row.get_mut("code_sha256").unwrap().as_object_mut().unwrap();
    for (name, digest) in hashes {
        *digest = json!(sha256_hex(source_bytes(name).as_bytes()));
    }
    let row = Strict::value(&serde_json::to_vec(&row).unwrap()).unwrap();
    PyJson::legacy().encode(&row).unwrap().into_bytes()
}

fn study() -> TempDir {
    let study = tempfile::tempdir().unwrap();
    let source = source(study.path());
    fs::create_dir(&source).unwrap();
    let declaration = declaration();
    let row: Value = serde_json::from_slice(&declaration).unwrap();
    for name in row.get("code_sha256").unwrap().as_object().unwrap().keys() {
        fs::write(source.join(name), source_bytes(name)).unwrap();
    }
    fs::write(study.path().join("declaration.json"), declaration).unwrap();
    study
}

fn snapshot(start: i64, suffix: u8, declaration: &[u8]) -> (String, Value) {
    let name = format!("snapshot-{start}-{suffix:032x}.json");
    let end = start / HOUR * HOUR;
    let markets = serde_json::from_slice::<Value>(DECLARATION)
        .unwrap()
        .get("markets")
        .unwrap()
        .clone();
    let value = json!({
        "schema_version": 1,
        "classification": "prospective_public_observations",
        "network": "mainnet",
        "declaration_sha256": sha256_hex(declaration),
        "started_at_ms": start,
        "completed_at_ms": start + 3000,
        "closed_history_start_ms": end - 180 * HOUR,
        "closed_history_end_ms": end,
        "earliest_judgment_ms": START + 90 * 24 * HOUR,
        "complete": false,
        "snapshot_atomic": false,
        "live_eligible": false,
        "performance_evaluated": false,
        "limitation": "synthetic observation envelope",
        "markets": markets,
        "snapshot_file": name,
    });
    (name, value)
}

fn write_snapshot(dir: &Path, start: i64, suffix: u8) -> (String, Vec<u8>) {
    let (name, value) = snapshot(start, suffix, &declaration());
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(dir.join(&name), &bytes).unwrap();
    (name, bytes)
}

fn assert_rejected(dir: &Path, message: &str) {
    let error = inspect_study(dir, &source(dir)).unwrap_err().to_string();
    assert!(error.contains(message), "expected {message:?} in {error:?}");
}

#[test]
fn legacy_declaration_round_trips_and_tracks_verbatim_snapshot_bytes() {
    let study = study();
    let (last_name, last_bytes) = write_snapshot(study.path(), START + 3 * HOUR, 0);
    let (first_name, first_bytes) = write_snapshot(study.path(), START, 0);
    let (next_name, _) = write_snapshot(study.path(), START + HOUR, 0);
    assert_eq!(
        PyJson::legacy()
            .encode(&Strict::value(DECLARATION).unwrap())
            .unwrap()
            .as_bytes(),
        DECLARATION
    );
    let intake = inspect_study(study.path(), &source(study.path())).unwrap();
    assert_eq!(intake.declaration_sha256, sha256_hex(&declaration()));
    let snapshots = intake.snapshots.as_slice();
    let [first, next, last] = snapshots else {
        unreachable!("expected all three snapshots");
    };
    assert_eq!(
        (&first.file, &next.file, &last.file),
        (&first_name, &next_name, &last_name)
    );
    assert_eq!(first.sha256, sha256_hex(&first_bytes));
    assert_eq!(last.sha256, sha256_hex(&last_bytes));
    assert!(first.consecutive && next.consecutive && !last.consecutive);
    assert_eq!(
        fs::read(study.path().join("declaration.json")).unwrap(),
        declaration()
    );
    assert_eq!(
        fs::read(study.path().join(first_name)).unwrap(),
        first_bytes
    );
    assert_eq!(fs::read(study.path().join(last_name)).unwrap(), last_bytes);
}

#[test]
fn unchanged_json_with_different_bytes_has_a_different_identity() {
    let study = study();
    let mut declaration = declaration();
    declaration.push(b'\n');
    fs::write(study.path().join("declaration.json"), &declaration).unwrap();
    write_snapshot(study.path(), START, 0);
    assert_rejected(study.path(), "Snapshot declaration hash mismatch");
    let (name, snapshot) = snapshot(START, 0, &declaration);
    fs::write(
        study.path().join(name),
        serde_json::to_vec(&snapshot).unwrap(),
    )
    .unwrap();
    assert_eq!(
        inspect_study(study.path(), &source(study.path()))
            .unwrap()
            .declaration_sha256,
        sha256_hex(&declaration)
    );
}

#[test]
fn rejects_missing_and_duplicate_observations() {
    let study = study();
    assert_rejected(study.path(), "at least one observation snapshot");
    write_snapshot(study.path(), START, 0);
    write_snapshot(study.path(), START + 1, 1);
    assert_rejected(study.path(), "Duplicate observation hour");
}

#[test]
fn distinguishes_late_adjacent_hours_from_overlapping_snapshots() {
    let study = study();
    let (name, mut snapshot) = snapshot(START, 0, &declaration());
    let next = START + 3_720_001;
    write_snapshot(study.path(), next, 0);
    let path = study.path().join(name);
    fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    let intake = inspect_study(study.path(), &source(study.path())).unwrap();
    assert!(!intake.snapshots.last().unwrap().consecutive);

    *snapshot.get_mut("completed_at_ms").unwrap() = json!(next);
    fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    assert_rejected(study.path(), "overlapping/disordered snapshot chronology");
}

#[test]
fn rejects_mutated_declarations_before_replay() {
    for (field, replacement, message) in [
        ("extra", json!(false), "unknown field"),
        ("schema_version", json!(1.0), "schema_version"),
        ("earliest_judgment_ms", json!(0), "90 days"),
        ("live_eligible", json!(true), "frozen forward protocol"),
        ("forward_protocol", json!({}), "frozen forward protocol"),
    ] {
        let study = study();
        let mut row: Value = serde_json::from_slice(&declaration()).unwrap();
        row.as_object_mut()
            .unwrap()
            .insert(field.into(), replacement);
        fs::write(
            study.path().join("declaration.json"),
            serde_json::to_vec(&row).unwrap(),
        )
        .unwrap();
        assert_rejected(study.path(), message);
    }
    for (key, message) in [
        ("forward.py", "Study code hash mismatch: forward.py"),
        ("extra.py", "Study code hash mismatch: extra.py"),
        ("../forward.py", "local Python module"),
    ] {
        let study = study();
        let mut row: Value = serde_json::from_slice(&declaration()).unwrap();
        row.get_mut("code_sha256")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert(key.into(), json!("0".repeat(64)));
        fs::write(
            study.path().join("declaration.json"),
            serde_json::to_vec(&row).unwrap(),
        )
        .unwrap();
        assert_rejected(study.path(), message);
    }
}

#[test]
fn rejects_retrofits_and_duplicate_keys() {
    let study = study();
    let mut row: Value = serde_json::from_slice(&declaration()).unwrap();
    row.as_object_mut().unwrap().remove("forward_protocol");
    fs::write(
        study.path().join("declaration.json"),
        serde_json::to_vec(&row).unwrap(),
    )
    .unwrap();
    assert_rejected(study.path(), "old observations cannot be retrofitted");
    let duplicated = format!(
        "{{\"schema_version\": 1, {}",
        String::from_utf8_lossy(DECLARATION).trim_start_matches('{')
    );
    fs::write(study.path().join("declaration.json"), duplicated).unwrap();
    assert_rejected(study.path(), "duplicate JSON key");
}

#[test]
fn rejects_mismatched_snapshot_identity_and_market_order() {
    for (key, replacement, message) in [
        ("started_at_ms", json!(START + 1), "filename differs"),
        ("snapshot_atomic", json!(true), "non-atomic"),
        (
            "closed_history_end_ms",
            json!(0),
            "180 closed hourly candles",
        ),
        ("markets", json!([]), "Every declared market"),
        ("extra", json!(false), "unknown field"),
    ] {
        let study = study();
        let (name, mut snapshot) = snapshot(START, 0, &declaration());
        snapshot
            .as_object_mut()
            .unwrap()
            .insert(key.into(), replacement);
        fs::write(
            study.path().join(name),
            serde_json::to_vec(&snapshot).unwrap(),
        )
        .unwrap();
        assert_rejected(study.path(), message);
    }
}

#[test]
fn verifies_the_bytes_of_every_declared_source_module() {
    let study = study();
    let frozen_source = tempfile::tempdir().unwrap();
    let path = study.path().join("declaration.json");
    let mut row: Value = serde_json::from_slice(&declaration()).unwrap();
    let hashes = row.get_mut("code_sha256").unwrap().as_object_mut().unwrap();
    for name in hashes.keys() {
        fs::copy(
            source(study.path()).join(name),
            frozen_source.path().join(name),
        )
        .unwrap();
    }
    let extra = frozen_source.path().join("additional.py");
    let original = b"# frozen source\n";
    fs::write(&extra, original).unwrap();
    hashes.insert("additional.py".into(), json!(sha256_hex(original)));
    let declaration = serde_json::to_vec(&row).unwrap();
    fs::write(path, &declaration).unwrap();
    let (name, value) = snapshot(START, 0, &declaration);
    fs::write(study.path().join(name), serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(inspect_study(study.path(), frozen_source.path()).is_ok());

    fs::write(extra, b"# changed source\n").unwrap();
    let error = inspect_study(study.path(), frozen_source.path()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Study code hash mismatch: additional.py")
    );
}

#[test]
fn rejects_symlink_and_fifo_without_following_or_waiting() {
    let study = study();
    let (name, _) = write_snapshot(study.path(), START, 0);
    let path = study.path().join(&name);
    let saved = study.path().join("saved");
    fs::rename(&path, &saved).unwrap();
    std::os::unix::fs::symlink(&saved, &path).unwrap();
    assert_rejected(study.path(), "regular local declaration or snapshot file");
    fs::remove_file(&path).unwrap();
    assert!(
        Command::new("mkfifo")
            .args(["-m", "400"])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert_rejected(study.path(), "regular local declaration or snapshot file");
}
