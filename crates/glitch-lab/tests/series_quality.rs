#![allow(clippy::unwrap_used)]

use std::{fs, process::Command};

use serde_json::Value;

#[test]
fn reports_quarantine_as_machine_readable_json_with_a_failure_exit_status() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("series.json");
    let valid = include_str!("../../glitch-data/tests/fixtures/archived-series.json");
    for (bytes, code, status) in [
        (valid.to_owned(), 0, "validated"),
        (
            valid.replace("\"volume\": \"50\"", "\"volume\": \"-50\""),
            2,
            "quarantined",
        ),
    ] {
        fs::write(&archive, &bytes).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .arg("validate-series")
            .arg(&archive)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.get("status").and_then(Value::as_str), Some(status));
        assert_eq!(
            report.get("live_eligible").and_then(Value::as_bool),
            Some(false)
        );
        let hash = glitch_canon::sha256_hex(bytes.as_bytes());
        assert_eq!(
            report.get("source_sha256").and_then(Value::as_str),
            Some(hash.as_str())
        );
        assert_eq!(fs::read_to_string(&archive).unwrap(), bytes);
        if code == 2 {
            assert_eq!(
                report.get("reason").and_then(Value::as_str),
                Some("invalid_volume")
            );
        }
    }
}
