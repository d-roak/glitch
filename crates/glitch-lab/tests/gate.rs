#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::{fs, path::Path};

use glitch_canon::sha256_hex;
use glitch_lab::viewer::Viewer;
use glitch_lab::{
    evidence::{Idea, InspectionLedger},
    gate,
    study::StudyDeclaration,
};
use glitch_store::{ArtifactStore, Registry, Table};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
enum Strategy {
    Null,
    PersistentEdge,
    TimingEdge,
    PersistentTimingEdge,
}

fn archive(n: usize, mut seed: u32, strategy: Strategy) -> Vec<u8> {
    let mut random = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 16
    };
    let mut open = 10_000_i32;
    let mut previous = None;
    let mut block_signal = 1;
    let mut rows = Vec::new();
    for index in 0..n {
        let signal = match strategy {
            Strategy::PersistentEdge => 1,
            Strategy::PersistentTimingEdge => {
                if index % 4 == 0 {
                    block_signal = if random() % 2 == 0 { 1 } else { -1 };
                }
                block_signal
            }
            Strategy::TimingEdge => {
                if index % 2 == 0 {
                    1
                } else {
                    -1
                }
            }
            Strategy::Null => {
                if random() % 2 == 0 {
                    1
                } else {
                    -1
                }
            }
        };
        let change = match strategy {
            Strategy::PersistentEdge | Strategy::TimingEdge | Strategy::PersistentTimingEdge => {
                let edge = 10 + (random() % 20) as i32;
                previous.unwrap_or(1) * edge
            }
            Strategy::Null => (random() % 101) as i32 - 50,
        };
        let trade = previous.filter(|_| index + 1 < n).map(
            |side: i32| json!({"side": side, "net_return": format!("{}e-5", side * change - 2)}),
        );
        rows.push(json!({"open": format!("{open}e-5"), "signal": signal,
            "fees": "0.00001", "slippage": "0.00001", "trade": trade}));
        previous = Some(signal);
        open += change;
    }
    serde_json::to_vec(&rows).unwrap()
}

fn study(id: &str, development: &[u8], holdout: &[u8], margin: &str) -> StudyDeclaration {
    StudyDeclaration::from_toml(&format!(
        r#"
id = "{id}"
declared_trials = 1
splitter = "label_intervals"
cost_cases = ["archived"]
delays = ["next_open"]
controls = ["shift_one_bar"]
[grid]
candidate = ["{id}"]
[layers]
[validation]
groups = 7
test_groups = 1
initial_train_groups = 1
embargo_ms = 3
max_label_horizon_ms = 3
[thresholds]
signal_shift_bars = "1"
round_trips = "100"
cost_multiplier = "2"
holdout_percent = "30"
holdout_sharpe = "0.5"
walk_forward_windows = "6"
profitable_windows = "5"
t_statistic = "3.0"
deflated_sharpe = "0.95"
[gate]
baseline_ladder = ["always_long", "sma_2_8", "sma_4_16", "momentum_4", "mean_reversion_8", "breakout_8", "random_direction"]
ladder_margin = "{margin}"
author = "test"
source = "synthetic"
first_open_ms = 1000
bar_ms = 1
bars = 400
development_sha256 = "{}"
holdout_sha256 = "{}"
"#,
        sha256_hex(development),
        sha256_hex(holdout)
    ))
    .unwrap()
}

fn run(root: &Path, seed: u32, strategy: Strategy, repeat: bool, corrupt: bool) -> Value {
    run_with_margin(root, seed, strategy, repeat, corrupt, "0")
}

fn run_with_margin(
    root: &Path,
    seed: u32,
    strategy: Strategy,
    repeat: bool,
    corrupt: bool,
    margin: &str,
) -> Value {
    let development = archive(280, seed, strategy);
    let holdout = archive(120, seed + 1, strategy);
    let registry = root.join("registry.sqlite3");
    let artifacts = ArtifactStore::new(root);
    let id = if repeat { "repeat" } else { "first" };
    let study = study(id, &development, &holdout, margin);
    let mut registry_writer = Registry::open_rw(&registry).unwrap();
    let idea = Idea {
        id: id.into(),
        run: "synthetic".into(),
        hypothesis: "An edge <persists>".into(),
        rationale: "Signals may be serially correlated".into(),
        failure_mode: "The edge may vanish after costs".into(),
    };
    idea.write(&study, &mut registry_writer, 0).unwrap();
    let duplicate = Idea {
        id: "another".into(),
        ..idea
    };
    assert!(duplicate.write(&study, &mut registry_writer, 0).is_err());
    let written = registry_writer.records(Table::LedgerEntries).unwrap();
    drop(registry_writer);
    let window = gate::holdout_window(&study).unwrap();
    let mut inspection = InspectionLedger::open(&registry, "owner").unwrap();
    if !repeat {
        inspection.seal(&window, 1).unwrap();
        inspection.unseal(&window, "owner", 2).unwrap();
    }
    gate::freeze(&study, &artifacts).unwrap();
    let dev = root.join("development.json");
    let held = root.join("holdout.json");
    fs::write(
        &dev,
        if corrupt {
            b"[".as_slice()
        } else {
            development.as_slice()
        },
    )
    .unwrap();
    fs::write(&held, holdout).unwrap();
    let verdict = gate::run(&study, &artifacts, &registry, &dev, &held, 3).unwrap();
    let before = inspection.events().unwrap();
    let duplicate = gate::run(&study, &artifacts, &registry, &dev, &held, 4).unwrap_err();
    assert!(duplicate.to_string().contains("already tested"));
    assert_eq!(inspection.events().unwrap().len(), before.len());
    let records = Registry::open_ro(&registry)
        .unwrap()
        .records(Table::LedgerEntries)
        .unwrap();
    assert_eq!(records.len(), if repeat { 6 } else { 3 });
    assert_eq!(&records[..written.len()], written.as_slice());
    let saved = serde_json::from_str::<Value>(&records.last().unwrap().payload_json).unwrap();
    let expected = json!({"declaration_sha256": study.sha256(),
        "event": {"event": "gated", "verdict": verdict}});
    let canonical = |value: &Value| {
        glitch_canon::Jcs::encode(
            &glitch_canon::Strict::value(value.to_string().as_bytes()).unwrap(),
        )
        .unwrap()
    };
    assert_eq!(canonical(&saved), canonical(&expected));
    verdict
}

#[test]
fn planted_edge_passes_deterministically_and_holdout_is_single_use() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let verdict = run(
        first.path(),
        42,
        Strategy::PersistentTimingEdge,
        false,
        false,
    );
    assert_eq!(verdict["status"], "PASS", "{verdict}");
    assert_eq!(verdict["live_eligible"], false);
    assert_eq!(verdict["n_trials_to_date"], 8);
    let ladder = &verdict["gates"]["beats-ladder"];
    assert_eq!(ladder["status"], "PASS");
    assert_eq!(ladder["value"]["rules"].as_array().unwrap().len(), 7);
    assert_eq!(
        ladder["value"]["rules"][0]["net_by_window"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    assert_eq!(
        verdict,
        run(
            second.path(),
            42,
            Strategy::PersistentTimingEdge,
            false,
            false
        )
    );
    let reused = run(
        first.path(),
        42,
        Strategy::PersistentTimingEdge,
        true,
        false,
    );
    assert_eq!(reused["status"], "FAIL");
    assert_eq!(reused["n_trials_to_date"], 16);
    assert_eq!(reused["gates"]["unseen_data"]["value"], Value::Null);
}

#[test]
fn random_signal_null_rarely_survives() {
    let passed = (0..64)
        .filter(|seed| {
            let dir = tempfile::tempdir().unwrap();
            run(dir.path(), *seed, Strategy::Null, false, false)["status"] == "PASS"
        })
        .count();
    assert!(passed <= 1, "{passed} null strategies passed");
}

#[test]
fn corrupt_development_fails_without_burning_holdout() {
    let root = tempfile::tempdir().unwrap();
    let result = run(root.path(), 42, Strategy::PersistentEdge, false, true);
    assert_eq!(result["status"], "FAIL");
    let registry = root.path().join("registry.sqlite3");
    let inspection = InspectionLedger::open(&registry, "owner").unwrap();
    assert_eq!(inspection.events().unwrap().len(), 3); // seal, unseal, development read
}

#[test]
fn profitable_next_open_replay_can_fail_the_one_bar_delay() {
    let root = tempfile::tempdir().unwrap();
    let result = run(root.path(), 42, Strategy::TimingEdge, false, false);
    assert_eq!(result["status"], "FAIL");
    assert_eq!(result["gates"]["costs"]["status"], "PASS");
    assert_eq!(result["gates"]["unseen_data"]["status"], "PASS");
    assert_eq!(result["gates"]["look_ahead"]["status"], "FAIL");
    assert_eq!(
        result["gates"]["look_ahead"]["shifted_gates"]["costs"]["status"],
        "FAIL"
    );
}

#[test]
fn hypothesis_funnel_golden() {
    let root = tempfile::tempdir().unwrap();
    run(
        root.path(),
        42,
        Strategy::PersistentTimingEdge,
        false,
        false,
    );
    run(root.path(), 42, Strategy::PersistentEdge, true, false);
    let path = root.path().join("registry.sqlite3");
    let viewer = Viewer::open(&path, None, None).unwrap();
    let html = viewer.funnel_html();
    assert_eq!(html, include_str!("fixtures/hypothesis-funnel.html"));
}

#[test]
fn tying_the_best_baseline_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    let result = run(root.path(), 42, Strategy::PersistentEdge, false, false);
    let ladder = &result["gates"]["beats-ladder"];
    assert_eq!(ladder["status"], "FAIL");
    assert_eq!(ladder["value"]["excess_net"], "0.00000");
    assert_eq!(result["status"], "FAIL");
}

#[test]
fn margin_is_strict_and_ladder_cannot_be_cherry_picked() {
    let root = tempfile::tempdir().unwrap();
    let result = run_with_margin(
        root.path(),
        42,
        Strategy::PersistentTimingEdge,
        false,
        false,
        "0.03261",
    );
    let ladder = &result["gates"]["beats-ladder"];
    assert_eq!(ladder["value"]["excess_net"], "0.03261");
    assert_eq!(ladder["status"], "FAIL");

    let study = study("invalid", b"[]", b"[]", "0");
    let json = study.canonical_json().replace(",\"random_direction\"", "");
    let truncated = StudyDeclaration::from_json(json.as_bytes()).unwrap();
    assert_ne!(truncated.sha256(), study.sha256());
    assert!(matches!(
        gate::freeze(&truncated, &ArtifactStore::new(root.path())),
        Err(gate::Error::Declaration)
    ));
}
