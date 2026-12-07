#![allow(clippy::unwrap_used, reason = "assert offline replay fixture results")]

use std::process::Command;

use glitch_store::ArtifactStore;
use serde_json::Value;

#[test]
fn cli_stores_a_replayable_delay_grid_with_fill_and_rejection_reasons() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/solana-fills.json"
    );
    let dir = tempfile::tempdir().unwrap();
    let run = || {
        let output = Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .args(["solana-fills", path])
            .arg(dir.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output);
        String::from_utf8(output.stdout).unwrap()
    };
    let digest = run();
    assert_eq!(digest, run());

    let store = ArtifactStore::new(dir.path());
    let bytes = store.get(digest.trim()).unwrap();
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        report
            .pointer("/live_execution_eligible")
            .and_then(Value::as_bool),
        Some(false)
    );
    let field = |key| report.pointer(key).and_then(Value::as_str);
    assert_eq!(field("/outcomes/0/quote_cash_change"), Some("-11.15"));
    assert_eq!(field("/outcomes/0/output"), Some("9.86"));
    assert_eq!(field("/outcomes/1/reason"), Some("slippage_cap"));
    assert_eq!(field("/outcomes/2/reason"), Some("no_observation"));
    assert_eq!(
        store.get(field("/input_sha256").unwrap()).unwrap(),
        std::fs::read(path).unwrap()
    );
}
