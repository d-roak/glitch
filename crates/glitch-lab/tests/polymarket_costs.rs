#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::{fs, path::PathBuf, process::Command};

use glitch_canon::sha256_hex;
use glitch_data::pm_archive::{self, cost_ledger::CostStudy};
use glitch_store::{ArtifactStore, Registry, Table};
use serde_json::{Value, json};

struct Fixture {
    directory: tempfile::TempDir,
    inputs: [PathBuf; 5],
    declaration: Vec<u8>,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let condition = format!("0x{}", "a".repeat(64));
        let payload = json!({
            "contracts": [{
                "condition_id": condition, "up_token": "1", "down_token": "2",
                "asset": "BTC", "interval_seconds": 300, "start_ms": 1000, "end_ms": 301000,
                "strike": "65000", "strike_source": "authoritative",
                "oracle": "chainlink_twap60", "twap_seconds": 60, "up_inclusive": true,
                "tick_size": "0.01", "min_shares": "5", "fee_rate": "0.05", "fee_exponent": 1,
                "rule_hash": "b".repeat(64), "regime": "synthetic"
            }],
            "books": [], "fills": [], "outcomes": [], "twap": []
        });
        let payload = serde_json::to_vec(&payload).unwrap();
        let manifest = json!({
            "schema_version": 1, "source_url": "https://example.test/fixture", "licence": "CC0-1.0",
            "retrieved_on": "2026-12-03", "byte_count": payload.len(), "sha256": sha256_hex(&payload),
            "coverage": {"start_ms": 1000, "end_ms": 400000},
            "regimes": [{
                "id": "synthetic", "window": {"start_ms": 1000, "end_ms": 400000},
                "twap": "prospective", "tag": {
                    "kind": "documented", "maker_fee_rate": "0", "fee_rate": "0.05",
                    "fee_exponent": 1, "rebate_schedule_id": "test",
                    "settlement_rule": "chainlink_twap60", "up_inclusive": true,
                    "taker_delay_ms": 150, "exchange_generation": "test", "effective_from_ms": 1000,
                    "source_urls": ["https://example.test/regime"], "retrieved_on": "2026-12-03",
                    "evidence": "synthetic"
                }
            }],
            "book_resolution": "coarse",
            "known_gaps": {"kind": "documented", "windows": []}
        });
        let manifest = serde_json::to_vec(&manifest).unwrap();
        let manifest_hash = sha256_hex(&manifest);
        let declaration = serde_json::to_vec_pretty(&json!({
            "schema_version": 1, "archive_manifest_sha256": manifest_hash,
            "condition_id": condition, "regime": "synthetic", "expiries_ms": [1000, 300000],
            "half_spread": "0.01", "buffer": "0", "role": {"kind": "taker"}
        }))
        .unwrap();
        let payload_path = directory.path().join("payload.json");
        let manifest_path = directory.path().join("manifest.json");
        let declaration_path = directory.path().join("declaration.json");
        fs::write(&payload_path, payload).unwrap();
        fs::write(&manifest_path, manifest).unwrap();
        fs::write(&declaration_path, &declaration).unwrap();
        Self {
            directory,
            inputs: [
                payload_path,
                manifest_path,
                manifest_hash.into(),
                declaration_path,
                sha256_hex(&declaration).into(),
            ],
            declaration,
        }
    }

    fn registry(&self) -> PathBuf {
        self.directory.path().join("registry.sqlite3")
    }

    fn publish(&self) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .args(["polymarket-costs", "publish"])
            .args(&self.inputs)
            .arg(self.registry())
            .arg(self.directory.path())
            .output()
            .unwrap()
    }
}

#[test]
fn publishes_the_exact_declaration_and_replayable_full_tick_ledger_once() {
    let fixture = Fixture::new();
    let output = fixture.publish();
    assert!(output.status.success(), "{output:?}");
    let retry = fixture.publish();
    assert!(retry.status.success(), "{retry:?}");
    assert_eq!(output.stdout, retry.stdout);

    let registry = Registry::open_ro(&fixture.registry()).unwrap();
    let records = registry.records(Table::Artifacts).unwrap();
    assert_eq!(records.len(), 1);
    let publication: Value = serde_json::from_slice(&output.stdout).unwrap();
    let stored: Value = serde_json::from_str(&records[0].payload_json).unwrap();
    assert_eq!(publication, stored);
    assert_eq!(publication["kind"], "polymarket_cost_ledger");
    assert_eq!(publication["regime"], "synthetic");

    let store = ArtifactStore::new(fixture.directory.path());
    let declaration_hash = fixture.inputs[4].to_str().unwrap();
    let declaration = store.get(declaration_hash).unwrap();
    assert_eq!(declaration, fixture.declaration);
    assert_eq!(publication["declaration_sha256"], declaration_hash);
    let ledger = store
        .get(publication["ledger_sha256"].as_str().unwrap())
        .unwrap();
    let archive = pm_archive::load(
        &fixture.inputs[0],
        &fixture.inputs[1],
        fixture.inputs[2].to_str().unwrap(),
    )
    .unwrap();
    CostStudy::from_json(&archive, &declaration, declaration_hash)
        .unwrap()
        .verify_report(&ledger)
        .unwrap();
    let ledger: Value = serde_json::from_slice(&ledger).unwrap();
    assert_eq!(ledger["rows"].as_array().unwrap().len(), 198);
    assert_eq!(ledger["rows"][94]["outcome"]["break_even"], "0.95238");
}

#[test]
fn invalid_pins_leave_no_publication_or_artifacts() {
    let mut fixture = Fixture::new();
    fixture.inputs[4] = "0".repeat(64).into();
    let output = fixture.publish();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cost declaration"));
    assert!(!fixture.registry().exists());
    assert!(!fixture.directory.path().join("sha256").exists());
}

#[test]
fn summary_accepts_a_payload_file_named_publish() {
    let fixture = Fixture::new();
    fs::rename(&fixture.inputs[0], fixture.directory.path().join("publish")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
        .current_dir(fixture.directory.path())
        .args(["polymarket-costs", "publish"])
        .args(&fixture.inputs[1..])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(summary["bands"].as_array().unwrap().len(), 20);
    assert!(!fixture.registry().exists());
}

#[test]
fn rejects_a_conflicting_registry_identity() {
    let fixture = Fixture::new();
    let identity = format!(
        "polymarket_cost_ledger:polymarket-cost-grid-v1:{}",
        fixture.inputs[4].display()
    );
    let registry = Registry::open_rw(&fixture.registry()).unwrap();
    let conflict = json!({"identity": identity, "ledger_sha256": "0".repeat(64)});
    registry.append(Table::Artifacts, 1, &conflict).unwrap();
    drop(registry);

    let output = fixture.publish();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("publication disagrees"));
    let records = Registry::open_ro(&fixture.registry())
        .unwrap()
        .records(Table::Artifacts)
        .unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&records[0].payload_json).unwrap(),
        conflict
    );
}
