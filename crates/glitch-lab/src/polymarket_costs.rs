use std::io;
use std::path::PathBuf;

use glitch_data::pm_archive::{self, cost_ledger::CostStudy};

pub const USAGE: &str = "glitch-lab polymarket-costs <payload.json> <manifest.json> <manifest-sha256> <declaration.json> <declaration-sha256>";

pub fn run(args: &[PathBuf]) -> Result<(), Box<dyn std::error::Error>> {
    let [
        payload,
        manifest,
        manifest_hash,
        declaration,
        declaration_hash,
    ] = args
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
    let study = CostStudy::from_json(&archive, &std::fs::read(declaration)?, declaration_hash)?;
    let report = study.summarize()?;
    serde_json::to_writer_pretty(io::stdout().lock(), &report)?;
    println!();
    Ok(())
}
