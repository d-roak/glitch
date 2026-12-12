use std::fs;
use std::process::Command;

use glitch_store::{Registry, Table};
use serde_json::json;

#[test]
fn export_is_a_frozen_verified_copy_and_never_replaces_a_file()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("registry.sqlite3");
    let other = dir.path().join("published");
    fs::create_dir(&other)?;
    let output = other.join("registry.sqlite3");
    let writer = Registry::open_rw(&source)?;
    let id = writer.append(Table::Runs, 1, &json!({"origin": "first"}))?;
    let export = |input: &std::path::Path, output: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .arg("export-snapshot")
            .arg(input)
            .arg(output)
            .output()
    };

    let result = export(&source, &output)?;
    assert!(result.status.success(), "{:?}", result.stderr);
    let reader = Registry::open_ro(&output)?;
    reader.verify()?;
    assert_eq!(reader.get(Table::Runs, id)?, writer.get(Table::Runs, id)?);
    let next = writer.append(Table::Runs, 2, &json!({"origin": "second"}))?;
    assert!(reader.get(Table::Runs, next)?.is_none());
    let original = fs::read(&output)?;
    assert!(!export(&source, &output)?.status.success());
    assert_eq!(fs::read(&output)?, original);

    let sidecar = source.with_file_name("registry.sqlite3-journal");
    assert!(!export(&source, &sidecar)?.status.success());
    assert!(!sidecar.exists());
    let missing = other.join("missing.sqlite3");
    assert!(
        !export(&missing, &other.join("other.sqlite3"))?
            .status
            .success()
    );
    assert_eq!(fs::read_dir(&other)?.count(), 1);
    Ok(())
}
