#![allow(clippy::unwrap_used)]

use std::{fs, process::Command};

#[test]
fn cli_reports_complete_export_and_rejects_duplicate_trial_keys() {
    let dir = tempfile::tempdir().unwrap();
    let plan = dir.path().join("plan.json");
    let panel = dir.path().join("panel.json");
    fs::write(
        &plan,
        r#"{
        "trial_ids":["a","b"], "score_unit":"fixture",
        "benchmark":"market_implied_probability", "cscv_blocks":2,
        "expected_block_length":2, "draws":99, "seed":70,
        "alpha_ppm":50000, "fdr_ppm":50000
    }"#,
    )
    .unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .arg("multitest-report")
            .arg(&plan)
            .arg(&panel)
            .output()
            .unwrap()
    };

    fs::write(
        &panel,
        r#"{"benchmark_scores":[1,1,1,1],"trial_scores":{"a":[2,2,2,2],"b":[0,0,0,0]}}"#,
    )
    .unwrap();
    let output = run();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: glitch_stats::multitest::Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report.report_only);
    assert_eq!(report.trials.get("a").unwrap().excess_sum, "4");

    fs::write(&panel, r#"{"benchmark_scores":[1,1,1,1],"trial_scores":{"a":[2,2,2,2],"a":[9,9,9,9],"b":[0,0,0,0]}}"#).unwrap();
    let output = run();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("duplicate JSON key"));
}
