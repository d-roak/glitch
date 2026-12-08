#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

fn run(root: &Path, destination: &Path) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
        .args(["import-legacy"])
        .arg(root)
        .arg(destination)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn archives_bytes_and_flags_changed_provenance_without_replacing_the_first_import() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = root.join("reports/demo");
    let destination = root.join("registry");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir(root.join("provenance")).unwrap();
    let digest = "a".repeat(64);
    fs::write(
        root.join("provenance/python-initial.sha256"),
        format!("{digest}  quant/study.py\n"),
    )
    .unwrap();
    let declaration = source.join("declaration.json");
    let original =
        format!("{{ \"study\": {{ \"code_sha256\": {{ \"study.py\": \"{digest}\" }} }} }}\n");
    fs::write(&declaration, &original).unwrap();
    let result = source.join("result.json");
    fs::write(&result, b"{\"net\": -5}\n").unwrap();
    let ledger = source.join("ledger.md");
    fs::write(&ledger, b"# Failed trial\n| BTC | no |\n").unwrap();
    let paths = [&declaration, &result, &ledger];
    let hashes = paths.map(|path| glitch_lab::legacy::digest(&fs::read(path).unwrap()));
    let first = run(root, &destination);
    assert_eq!(first, run(root, &destination));
    assert_eq!(
        hashes,
        paths.map(|path| glitch_lab::legacy::digest(&fs::read(path).unwrap()))
    );
    let report: Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(
        report[0]["run"]["frozen_source"],
        "valid_under_frozen_source"
    );
    assert_eq!(report[0]["run"]["badge"], "STALE");
    assert_eq!(report[0]["run"]["live_eligible"], false);
    assert_eq!(report[0]["run"]["replay"]["study_id"], "demo");
    assert_eq!(
        report[0]["run"]["artifacts"][1]["ledger_index"][0]["heading"],
        "Failed trial"
    );
    let blobs = glitch_store::ArtifactStore::new(destination.join("artifacts"));
    for (path, hash) in paths.into_iter().zip(&hashes) {
        assert_eq!(blobs.get(hash).unwrap(), fs::read(path).unwrap());
    }

    fs::write(&declaration, format!("{original}\n")).unwrap();
    let edited = run(root, &destination);
    assert_eq!(edited, run(root, &destination));
    let report: Value = serde_json::from_slice(&edited).unwrap();
    assert_eq!(report[0]["run"]["frozen_source"], "mismatch");
    assert_eq!(
        report[0]["run"]["artifacts"][0]["provenance_file_changed"],
        true
    );
    assert_eq!(blobs.get(&hashes[0]).unwrap(), original.as_bytes());
    let registry = glitch_store::Registry::open_ro(&destination.join("registry.sqlite")).unwrap();
    assert!(
        registry
            .get(glitch_store::Table::Runs, 2)
            .unwrap()
            .is_some()
    );
    assert!(
        registry
            .get(glitch_store::Table::Runs, 3)
            .unwrap()
            .is_none()
    );
}

#[test]
fn archives_committed_studies_without_mutating_sources() {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("checkout");
    let docs = root.join("docs/experiments");
    fs::create_dir_all(&docs).unwrap();
    fs::create_dir(root.join("provenance")).unwrap();
    let mut paths = Vec::new();
    for entry in fs::read_dir(checkout.join("docs/experiments")).unwrap() {
        let entry = entry.unwrap();
        let destination = docs.join(entry.file_name());
        fs::copy(entry.path(), &destination).unwrap();
        paths.push(destination);
    }
    let manifest = root.join("provenance/python-initial.sha256");
    fs::copy(checkout.join("provenance/python-initial.sha256"), &manifest).unwrap();
    paths.push(manifest);
    let hashes = || {
        paths
            .iter()
            .map(|path| glitch_lab::legacy::digest(&fs::read(path).unwrap()))
            .collect::<Vec<_>>()
    };
    let before = hashes();
    let output = run(&root, temp.path());
    assert_eq!(before, hashes());
    let report: Vec<Value> = serde_json::from_slice(&output).unwrap();
    for study in [
        "carry-001",
        "ibs-001",
        "pairs-001",
        "replication-001",
        "replication-002",
        "strategy-batch-001",
        "ticks-001",
        "unit-carry-001",
        "unit-sol-001",
    ] {
        let run = &report
            .iter()
            .find(|row| row["run"]["study_id"] == study)
            .unwrap()["run"];
        assert_eq!(run["provenance"], "imported_legacy");
        assert_eq!(run["live_eligible"], false);
        assert!(
            run["artifacts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|artifact| { artifact["provenance_file_changed"] == false })
        );
    }

    let output = preview(&root);
    assert!(output.status.success());
    let inventory: Value = serde_json::from_slice(&output.stdout).unwrap();
    let inventory = inventory["studies"].as_array().unwrap();
    assert_eq!(inventory.len(), report.len());
    for (planned, recorded) in inventory.iter().zip(report) {
        let recorded = &recorded["run"];
        assert_eq!(planned["study_id"], recorded["study_id"]);
        let planned_files = planned["artifacts"].as_array().unwrap();
        let recorded_files = recorded["artifacts"].as_array().unwrap();
        assert_eq!(planned_files.len(), recorded_files.len());
        for (planned_file, recorded_file) in planned_files.iter().zip(recorded_files) {
            assert_eq!(planned_file["source_path"], recorded_file["source_path"]);
            assert_eq!(planned_file["sha256"], recorded_file["sha256"]);
        }
    }

    let edited = docs.join("ibs-001-provenance.json");
    let mut bytes = fs::read(&edited).unwrap();
    bytes.push(b'\n');
    fs::write(&edited, &bytes).unwrap();
    let fresh_registry = temp.path().join("fresh");
    let output = run(&root, &fresh_registry);
    let edited_report: Vec<Value> = serde_json::from_slice(&output).unwrap();
    let row = edited_report
        .iter()
        .find(|row| row["run"]["study_id"] == "ibs-001")
        .unwrap();
    assert_eq!(row["run"]["frozen_source"], "mismatch");
    assert!(
        row["run"]["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|artifact| { artifact["provenance_file_changed"] == true })
    );
    assert_eq!(fs::read(&edited).unwrap(), bytes);
}

fn preview(root: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
        .args(["import-legacy", "--dry-run"])
        .arg(root)
        .output()
        .unwrap()
}

#[test]
fn previews_committed_counts_and_rejects_truncated_ledger_without_writes() {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let docs = root.join("docs/experiments");
    fs::create_dir_all(&docs).unwrap();
    fs::create_dir(root.join("provenance")).unwrap();
    fs::copy(
        checkout.join("provenance/python-initial.sha256"),
        root.join("provenance/python-initial.sha256"),
    )
    .unwrap();
    for entry in fs::read_dir(checkout.join("docs/experiments")).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), docs.join(entry.file_name())).unwrap();
    }
    let snapshot = || {
        let mut files = fs::read_dir(&docs)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                (path.clone(), fs::read(path).unwrap())
            })
            .collect::<Vec<_>>();
        files.sort();
        files
    };
    let before = snapshot();
    let output = preview(root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["counts"],
        serde_json::json!({
            "strategy_batch_comparisons": 140,
            "replication_comparisons": 42,
            "internet_research_comparisons": 47,
            "ibs_daily_pairs": 198,
            "tick_records": 328156
        })
    );
    assert_eq!(report["dry_run"], true);
    assert_eq!(root.read_dir().unwrap().count(), 2);
    assert_eq!(before, snapshot());

    let ledger = docs.join("strategy-batch-001-ledger.md");
    let original = fs::read_to_string(&ledger).unwrap();
    let first_btc = original
        .lines()
        .find(|line| line.starts_with("| BTC |"))
        .unwrap();
    let missing_row = original.replacen(&format!("{first_btc}\n"), "", 1);
    fs::write(&ledger, &missing_row).unwrap();
    let output = preview(root);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("expected 140, found 139"));
    assert_eq!(fs::read_to_string(&ledger).unwrap(), missing_row);

    let unknown_column = original.replacen("| Net % |", "| Unknown % |", 1);
    fs::write(&ledger, &unknown_column).unwrap();
    let output = preview(root);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid table header"));
    assert_eq!(fs::read_to_string(ledger).unwrap(), unknown_column);
    assert_eq!(root.read_dir().unwrap().count(), 2);
}
