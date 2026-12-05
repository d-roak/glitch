#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::{fs, io::Write, path::Path};

use flate2::{Compression, write::GzEncoder};
use glitch_canon::sha256_hex;
use glitch_collect::ticks::verify_archive;
use serde_json::{Value, json};

const PONG: &str = r#"{"kind":"message","received_ms":1000,"monotonic_ns":10,"connection":1,"payload":{"channel":"pong"}}"#;

fn write_archive(root: &Path, records: &str, count: u64) {
    fs::create_dir(root.join("source")).unwrap();
    let source = b"# frozen collector\n";
    fs::write(root.join("source/ticks.py"), source).unwrap();
    let declaration = json!({
        "schema_version": 1,
        "classification": "public_tick_capture_not_strategy_validation",
        "declared_at_ms": 1000,
        "live_eligible": false,
        "coins": ["BTC"],
        "channels": ["bbo", "l2Book", "trades"],
        "requested_seconds": 1,
        "max_raw_bytes": 1_048_576,
        "max_records": 10,
        "code_sha256": {"ticks.py": sha256_hex(source)}
    });
    let declaration = serde_json::to_vec(&declaration).unwrap();
    fs::write(root.join("declaration.json"), &declaration).unwrap();
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(records.as_bytes()).unwrap();
    let gzip = gzip.finish().unwrap();
    fs::write(root.join("events-0000.jsonl.gz"), &gzip).unwrap();
    let summary = json!({
        "declaration_sha256": sha256_hex(&declaration),
        "ended_at_ms": 1001,
        "live_eligible": false,
        "complete": false,
        "continuous_connection": false,
        "records": count,
        "raw_bytes": records.len(),
        "trade_events": 0,
        "files": {"events-0000.jsonl.gz": {"sha256": sha256_hex(&gzip), "bytes": gzip.len()}}
    });
    fs::write(
        root.join("summary.json"),
        serde_json::to_vec(&summary).unwrap(),
    )
    .unwrap();
}

#[test]
fn accepts_finalized_failed_capture() {
    let dir = tempfile::tempdir().unwrap();
    let records = format!(
        "{PONG}\n{}\n",
        json!({"kind":"disconnect","received_ms":1001,"monotonic_ns":11,"connection":1,
               "payload":{"reason":"timeout"}})
    );
    write_archive(dir.path(), &records, 2);
    let result = verify_archive(dir.path()).unwrap();
    assert_eq!(result.records, 2);
    assert!(!result.complete);
    assert!(!result.continuous_connection);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
}

#[test]
fn rejects_tampering_with_declared_source_or_chunks() {
    for name in [
        "source/ticks.py",
        "events-0000.jsonl.gz",
        "declaration.json",
    ] {
        let dir = tempfile::tempdir().unwrap();
        write_archive(dir.path(), &format!("{PONG}\n"), 1);
        fs::write(dir.path().join(name), b"changed").unwrap();
        assert!(verify_archive(dir.path()).is_err(), "{name}");
    }
}

#[test]
fn rejects_invalid_records_even_with_valid_chunk_hashes() {
    let mut trade: Value = serde_json::from_str(PONG).unwrap();
    trade["payload"] = json!({"channel":"trades","data":[{"coin":"BTC","time":1000,"tid":1,
        "hash":"public","side":"B","px":"10","sz":"1","users":["one","two"]}]});
    for records in [
        PONG.to_owned(),
        format!(
            "{PONG}\n{}\n",
            PONG.replace("\"monotonic_ns\":10", "\"monotonic_ns\":9")
        ),
        format!(
            "{}\n",
            PONG.replace("\"connection\":1", "\"connection\":1,\"connection\":1")
        ),
        format!("{trade}\n"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        write_archive(dir.path(), &records, records.lines().count() as u64);
        assert!(verify_archive(dir.path()).is_err(), "{records}");
    }
}

#[test]
fn rejects_summary_total_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &format!("{PONG}\n"), 2);
    assert!(verify_archive(dir.path()).is_err());
}

#[test]
fn rejects_truncated_gzip_with_matching_manifest() {
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &format!("{PONG}\n"), 1);
    let path = dir.path().join("events-0000.jsonl.gz");
    let mut gzip = fs::read(&path).unwrap();
    gzip.truncate(gzip.len() - 3);
    fs::write(&path, &gzip).unwrap();
    let path = dir.path().join("summary.json");
    let mut summary: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    summary["files"]["events-0000.jsonl.gz"] =
        json!({"sha256": sha256_hex(&gzip), "bytes": gzip.len()});
    fs::write(&path, serde_json::to_vec(&summary).unwrap()).unwrap();
    assert!(verify_archive(dir.path()).is_err());
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_source_even_if_the_hash_matches() {
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &format!("{PONG}\n"), 1);
    let archive_source = dir.path().join("source/ticks.py");
    let original = dir.path().join("original.py");
    fs::rename(&archive_source, &original).unwrap();
    std::os::unix::fs::symlink(original, archive_source).unwrap();
    assert!(verify_archive(dir.path()).is_err());
}
