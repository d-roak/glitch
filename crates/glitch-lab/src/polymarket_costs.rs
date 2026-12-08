use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use glitch_canon::Strict;
use glitch_data::pm_archive::{self, cost_ledger::CostStudy};
use glitch_store::{ArtifactStore, Registry, Table};
use serde_json::{Value, json};

pub const USAGE: &str = "glitch-lab polymarket-costs <payload.json> <manifest.json> <manifest-sha256> <declaration.json> <declaration-sha256>
       glitch-lab polymarket-costs publish <payload.json> <manifest.json> <manifest-sha256> <declaration.json> <declaration-sha256> <registry.sqlite3> <existing-artifact-directory>";

pub fn run(args: &[PathBuf]) -> Result<(), Box<dyn std::error::Error>> {
    let (inputs, destination) = match args {
        [operation, inputs @ .., registry, artifacts]
            if inputs.len() == 5 && operation.as_os_str() == "publish" =>
        {
            (inputs, Some((registry, artifacts)))
        }
        inputs => (inputs, None),
    };
    let [
        payload,
        manifest,
        manifest_hash,
        declaration,
        declaration_hash,
    ] = inputs
    else {
        return Err(USAGE.into());
    };
    let manifest_hash = manifest_hash
        .to_str()
        .ok_or("manifest hash must be UTF-8")?;
    let declaration_hash = declaration_hash
        .to_str()
        .ok_or("declaration hash must be UTF-8")?;
    let archive = pm_archive::load(payload, manifest, manifest_hash)?;
    let declaration = std::fs::read(declaration)?;
    let study = CostStudy::from_json(&archive, &declaration, declaration_hash)?;
    let stdout = io::stdout().lock();
    if let Some((registry, artifacts)) = destination {
        let ledger = study.evaluate()?;
        let ledger_bytes = serde_json::to_vec(&ledger)?;
        let store = ArtifactStore::new(artifacts);
        // Make both blobs durable before committing the reference in SQLite.
        let declaration_sha256 = store.put(&declaration)?;
        let ledger_sha256 = store.put(&ledger_bytes)?;
        let engine_id = ledger.engine_id();
        let identity = format!("polymarket_cost_ledger:{engine_id}:{declaration_sha256}");
        let publication = json!({
            "schema_version": 1,
            "kind": "polymarket_cost_ledger",
            "identity": identity,
            "engine_id": engine_id,
            "regime": ledger.regime(),
            "archive_manifest_sha256": manifest_hash,
            "declaration_sha256": declaration_sha256,
            "ledger_sha256": ledger_sha256,
        });
        let now = i64::try_from(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_millis(),
        )?;
        let record = Registry::open_rw(registry)?.get_or_append(
            Table::Artifacts,
            now,
            &identity,
            &publication,
        )?;
        if Strict::decode::<Value>(record.payload_json.as_bytes())? != publication {
            return Err(
                "existing cost ledger publication disagrees with computed artifact references"
                    .into(),
            );
        }
        serde_json::to_writer_pretty(stdout, &publication)?;
    } else {
        serde_json::to_writer_pretty(stdout, &study.summarize()?)?;
    }
    println!();
    Ok(())
}
