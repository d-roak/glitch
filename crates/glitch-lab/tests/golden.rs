#![allow(clippy::unwrap_used)]

use std::process::Command;

#[test]
fn golden_check_replays_the_committed_hourly_fixture() {
    let output = Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
        .args(["golden", "check"])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("hourly-paper-v1"));
}
