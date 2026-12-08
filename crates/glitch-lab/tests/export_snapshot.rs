use std::fs;
use std::process::Command;

use glitch_store::{Registry, Table};
use serde_json::json;

#[test]
fn export_is_a_frozen_verified_copy_and_never_replaces_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("registry.sqlite3");
    let other = dir.path().join("published");
    fs::create_dir(&other).unwrap();
    let output = other.join("registry.sqlite3");
    let writer = Registry::open_rw(&source).unwrap();
    let id = writer
        .append(Table::Runs, 1, &json!({"origin": "first"}))
        .unwrap();
    let export = |input: &std::path::Path, output: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .arg("export-snapshot")
            .arg(input)
            .arg(output)
            .output()
            .unwrap()
    };

    let result = export(&source, &output);
    assert!(result.status.success(), "{:?}", result.stderr);
    let reader = Registry::open_ro(&output).unwrap();
    reader.verify().unwrap();
    assert_eq!(
        reader.get(Table::Runs, id).unwrap(),
        writer.get(Table::Runs, id).unwrap()
    );
    let next = writer
        .append(Table::Runs, 2, &json!({"origin": "second"}))
        .unwrap();
    assert!(reader.get(Table::Runs, next).unwrap().is_none());
    let original = fs::read(&output).unwrap();
    assert!(!export(&source, &output).status.success());
    assert_eq!(fs::read(&output).unwrap(), original);

    let sidecar = source.with_file_name("registry.sqlite3-journal");
    assert!(!export(&source, &sidecar).status.success());
    assert!(!sidecar.exists());
    let missing = other.join("missing.sqlite3");
    assert!(
        !export(&missing, &other.join("other.sqlite3"))
            .status
            .success()
    );
    let mock = dir.path().join("mock-research.sqlite3");
    Registry::open_rw(&mock).unwrap();
    let result = export(&mock, &other.join("mock.sqlite3"));
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("mock registries"));
    fs::write(dir.path().join(".glitch-lab-mock"), "glitch-lab mock v1\n").unwrap();
    let result = export(&source, &other.join("mock.sqlite3"));
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("mock registries"));
    assert_eq!(fs::read_dir(&other).unwrap().count(), 1);
}
