#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use glitch_store::{Error, Registry, Table};
use proptest::prelude::*;
use rusqlite::Connection;
use serde_json::json;
use tempfile::tempdir;

const TABLES: [(Table, &str); 6] = [
    (Table::Runs, "runs"),
    (Table::RunEvents, "run_events"),
    (Table::Datasets, "datasets"),
    (Table::Artifacts, "artifacts"),
    (Table::LedgerEntries, "ledger_entries"),
    (Table::Inspections, "inspections"),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    #[test]
    fn rejects_mutations_in_every_table(value in any::<i32>(), timestamp in 0..i64::MAX) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("lab.sqlite3");
        let writer = Registry::open_rw(&path).unwrap();
        let raw = Connection::open(&path).unwrap();
        raw.pragma_update(None, "recursive_triggers", false).unwrap();
        for (table, name) in TABLES {
            let id = writer.append(table, timestamp, &json!(value)).unwrap();
            let before = writer.get(table, id).unwrap().unwrap();
            for statement in [
                format!("UPDATE OR IGNORE {name} SET id = id, created_at_ms = 0, payload_json = 'null', payload_sha256 = payload_sha256 WHERE id = {id}"),
                format!("DELETE FROM {name} WHERE id = {id}"),
                format!("INSERT OR REPLACE INTO {name} SELECT * FROM {name} WHERE id = {id}"),
                format!("INSERT INTO {name} SELECT * FROM {name} WHERE id = {id} ON CONFLICT(id) DO UPDATE SET created_at_ms = 0"),
            ] {
                let err = raw.execute(&statement, []).unwrap_err();
                prop_assert_eq!(
                    err.sqlite_error().unwrap().extended_code,
                    rusqlite::ffi::SQLITE_CONSTRAINT_TRIGGER
                );
            }
            prop_assert_eq!(writer.get(table, id).unwrap().unwrap(), before);
            prop_assert!(writer.append(table, timestamp, &json!(value)).unwrap() > id);
        }
    }
}

#[test]
fn rejects_future_schema_and_unsettled_snapshots() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("lab.sqlite3");
    drop(Registry::open_rw(&path).unwrap());
    let journal = path.with_extension("sqlite3-journal");
    std::fs::write(&journal, b"journal").unwrap();
    assert!(matches!(
        Registry::open_ro(&path),
        Err(Error::UnsettledSnapshot)
    ));
    std::fs::remove_file(journal).unwrap();
    let raw = Connection::open(&path).unwrap();
    raw.pragma_update(None, "user_version", 2).unwrap();
    drop(raw);
    assert!(matches!(
        Registry::open_ro(&path),
        Err(Error::UnsupportedVersion(2))
    ));
    assert!(matches!(
        Registry::open_rw(&path),
        Err(Error::UnsupportedVersion(2))
    ));
}

#[test]
fn killed_writer_rolls_back_spilled_pages() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("lab.sqlite3");
    let writer = Registry::open_rw(&path).unwrap();
    let committed = writer.append(Table::Runs, 1, &json!("committed")).unwrap();
    drop(writer);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_writer_child", "--nocapture"])
        .env("GLITCH_STORE_CRASH_TEST_PATH", &path)
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    let ready = output.lines().any(|line| line.unwrap() == "write pending");
    let sidecar = path.with_extension("sqlite3-journal");
    let pending = sidecar.metadata();
    let ro = Registry::open_ro(&path);
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    assert!(ready);
    assert!(pending.unwrap().len() > 512);
    assert!(matches!(ro, Err(Error::UnsettledSnapshot)));

    let writer = Registry::open_rw(&path).unwrap();
    assert_eq!(
        writer
            .get(Table::Runs, committed)
            .unwrap()
            .unwrap()
            .payload_json,
        "\"committed\""
    );
    assert!(writer.get(Table::Runs, committed + 1).unwrap().is_none());
    let db = Connection::open(&path).unwrap();
    let health: String = db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(health, "ok");
}

#[test]
fn crash_writer_child() {
    let Some(path) = std::env::var_os("GLITCH_STORE_CRASH_TEST_PATH") else {
        return;
    };
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "PRAGMA synchronous=FULL;
         PRAGMA cache_size=2;
         BEGIN IMMEDIATE;
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<16)
         INSERT INTO runs(created_at_ms, payload_json, payload_sha256)
             SELECT 2, json_quote(hex(zeroblob(16384))), printf('%064d',0)
             FROM seq;",
    )
    .unwrap();
    println!("write pending");
    std::io::stdout().flush().unwrap();
    std::io::stdin().read_line(&mut String::new()).unwrap();
}
