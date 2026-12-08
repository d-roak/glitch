#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::{fs, process::Command};

use glitch_lab::{
    compare::leaderboard::{Leaderboard, LeaderboardError},
    evidence::{TrialLedger, TrialOutcome},
    study::StudyDeclaration,
};
use glitch_store::ArtifactStore;
use serde_json::{Value, json};

const STUDY: &str = r#"
id = "test"
declared_trials = 8
inherited_trials = 24
splitter = "chronological"
cost_cases = ["base"]
delays = ["next open"]
controls = ["cash"]
[thresholds]
drawdown = "0.05"
[grid]
market = ["BTC", "ETH"]
signal = ["a", "b"]
sizing = ["one", "two"]
[layers.probability]
primary = "reference"
challengers = []
guards = []
"#;

fn scores(study: &StudyDeclaration) -> Value {
    json!({
        "declaration_sha256": study.sha256(),
        "metric": "net score",
        "scores": study.cells().iter().take(2).enumerate().map(|(i, cell)| {
            json!({"cell": cell, "value": (["-0.1", "0.2"][i]), "interval": null})
        }).collect::<Vec<_>>(),
    })
}

#[test]
fn incomplete_leaderboard_keeps_trial_accounting_in_every_rendering() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite3");
    let artifacts = ArtifactStore::new(dir.path());
    let mut writer = TrialLedger::open(&path, &artifacts, &study).unwrap();
    for (cell, outcome) in study.cells().iter().zip([
        TrialOutcome::Rejected,
        TrialOutcome::Passed,
        TrialOutcome::Failed,
        TrialOutcome::Unavailable,
        TrialOutcome::Untestable,
    ]) {
        writer.record(cell, outcome, 1).unwrap();
    }
    let input = scores(&study).to_string();
    let board = Leaderboard::read(&study, &path, input.as_bytes()).unwrap();
    let declared = serde_json::to_value(&board).unwrap();
    assert_eq!(declared["rows"][0]["cell"], json!(study.cells()[0]));
    assert_eq!(declared["rows"][0]["rank"], Value::Null);
    assert_eq!(declared["rows"].as_array().unwrap().len(), 8);
    assert_eq!(
        declared["counts"],
        json!({
            "n_declared": 8, "n_total": 32, "n_completed": 2, "n_failed": 1,
            "n_unavailable": 1, "n_untestable": 1, "n_pending": 3
        })
    );

    assert!(matches!(
        board.ablation("sizing"),
        Err(LeaderboardError::Incomplete(3))
    ));
    let ranked = board.sort_metric().unwrap().top(1);
    let declaration = dir.path().join("study.toml");
    let score_file = dir.path().join("scores.json");
    fs::write(&declaration, STUDY).unwrap();
    fs::write(&score_file, input).unwrap();
    let cli = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .arg("leaderboard")
            .args([&declaration, &path, &score_file])
            .args(options)
            .output()
            .unwrap()
    };
    let rejected = cli(&["--top", "1"]);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("--top requires --sort metric"));
    let text = cli(&["--sort", "metric", "--top", "1"]);
    assert!(text.status.success());
    assert_eq!(String::from_utf8(text.stdout).unwrap(), ranked.markdown());

    let output = serde_json::to_value(&ranked).unwrap();
    assert_eq!(output["rows"][0]["cell"], json!(study.cells()[1]));
    assert_eq!(output["rows"][0]["rank"], 1);
    assert_eq!(output["rows"].as_array().unwrap().len(), 1);
    assert_eq!(output["live_eligible"], false);
    let json_cli = cli(&["--sort", "metric", "--top", "1", "--format", "json"]);
    assert!(json_cli.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&json_cli.stdout).unwrap(),
        output
    );
    let html_cli = cli(&["--sort", "metric", "--top", "1", "--format", "html"]);
    assert!(html_cli.status.success());
    assert_eq!(String::from_utf8(html_cli.stdout).unwrap(), ranked.html());
    let banner = "best of N=32; adjusted: unadjusted (N=32)";
    let summary = "INCOMPLETE · pending: 3 · declared: 8 · total: 32 · completed: 2 · failed: 1 · unavailable: 1 · untestable: 1";
    assert_eq!(output["banner"], banner);
    assert_eq!(output["summary"], summary);
    assert_eq!(ranked.markdown().lines().nth(2), Some(summary));
    assert_eq!(ranked.markdown().lines().nth(4), Some(banner));
    assert!(
        ranked
            .html()
            .contains(&format!("<p>{summary}</p><p>{banner}</p>"))
    );

    let mut unknown = scores(&study);
    unknown["scores"][0]["unexpected"] = json!(true);
    assert!(matches!(
        Leaderboard::read(&study, &path, unknown.to_string().as_bytes()),
        Err(LeaderboardError::Json(_))
    ));
    let mut interval = scores(&study);
    interval["scores"][0]["interval"] = json!({"low":"0","high":"1"});
    assert!(matches!(
        Leaderboard::read(&study, &path, interval.to_string().as_bytes()),
        Err(LeaderboardError::InvalidInterval)
    ));

    let mut invalid = scores(&study);
    invalid["scores"][1]["cell"] = json!(study.cells()[2]);
    assert!(matches!(
        Leaderboard::read(&study, &path, invalid.to_string().as_bytes()),
        Err(LeaderboardError::InvalidScoreCell)
    ));
}

#[test]
fn unknown_inherited_count_blocks_ranking_and_top() {
    let study = StudyDeclaration::from_toml(&STUDY.replace("inherited_trials = 24", "")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite3");
    let artifacts = ArtifactStore::new(dir.path());
    TrialLedger::open(&path, &artifacts, &study).unwrap();
    let input = json!({"declaration_sha256": study.sha256(), "metric":"score", "scores":[]});
    let board = Leaderboard::read(&study, &path, input.to_string().as_bytes()).unwrap();
    assert!(matches!(
        board.sort_metric(),
        Err(LeaderboardError::UnknownTotal)
    ));
}

#[test]
fn complete_grid_only_pairs_cells_that_differ_on_the_requested_axis() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registry.sqlite3");
    let artifacts = ArtifactStore::new(dir.path());
    let mut writer = TrialLedger::open(&path, &artifacts, &study).unwrap();
    let mut values = Vec::new();
    for (i, cell) in study.cells().iter().enumerate() {
        writer.record(cell, TrialOutcome::Rejected, 1).unwrap();
        values.push(json!({"cell":cell, "value":i.to_string(), "interval":null}));
    }
    let input = json!({"declaration_sha256": study.sha256(), "metric":"score", "scores":values});
    let board = Leaderboard::read(&study, &path, input.to_string().as_bytes()).unwrap();
    let deltas = board.ablation("sizing").unwrap();
    assert_eq!(deltas.len(), 4);
    for delta in deltas {
        assert_eq!(delta.from["market"], delta.to["market"]);
        assert_eq!(delta.from["signal"], delta.to["signal"]);
        assert_eq!(delta.from["sizing"], "one");
        assert_eq!(delta.to["sizing"], "two");
        assert_eq!(delta.difference, "1");
    }
}
