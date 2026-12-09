#![allow(clippy::unwrap_used, clippy::float_arithmetic)]

use glitch_lab::{
    evidence::{EvidenceError, TrialLedger, TrialOutcome},
    study::{StudyDeclaration, StudyError},
};

const STUDY: &str = r#"
id = "btc-delayed-order-flow"
declared_trials = 6
splitter = "purged_walk_forward"
cost_cases = ["no_execution_probability_diagnostic"]
delays = []
controls = ["executable", "no_signal", "queue_probe"]
layers = {}

[thresholds]
prior = "no_edge"

[validation]
groups = 4
test_groups = 1
initial_train_groups = 2
embargo_ms = 600000
max_label_horizon_ms = 300000

[grid]
feature = ["bbo_ofi", "trade_flow", "integrated_ofi"]
direction = ["continuation", "reversal"]

[order_flow]
market = "BTC"
window_ms = 10000
horizon_ms = 300000
delay_ms = 1250
measured_latency_ms = 250
max_quote_gap_ms = 2000
max_source_age_ms = 1000
max_clock_divergence_ms = 100
haircut_bps = 2500
"#;

#[test]
fn freezes_shared_settings_and_resolves_only_declared_cells() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let plan = study.order_flow().unwrap();
    assert_eq!(plan.market(), "BTC");
    assert_eq!(plan.horizon_ms(), 300_000);
    assert_eq!(study.cells().len(), 6);
    let restored = StudyDeclaration::from_json(study.canonical_json().as_bytes()).unwrap();
    assert_eq!(restored.sha256(), study.sha256());
    let changed = StudyDeclaration::from_toml(&STUDY.replace("1250", "1251")).unwrap();
    assert_ne!(changed.sha256(), study.sha256());
    for cell in study.cells() {
        let (_, variant) = study.order_flow_variant(cell).unwrap();
        assert_eq!(
            variant.forecast(0.5, 1.0).unwrap() > 0.5,
            cell["direction"] == "continuation"
        );
        assert_eq!(variant.haircut.to_bits(), 0.25_f64.to_bits());
    }
    let subset = StudyDeclaration::from_toml(
        &STUDY
            .replace("declared_trials = 6", "declared_trials = 3")
            .replace(", \"reversal\"", ""),
    )
    .unwrap();
    for cell in study
        .cells()
        .iter()
        .filter(|cell| cell["direction"] == "reversal")
    {
        assert!(subset.order_flow_variant(cell).is_none());
    }
}

#[test]
fn rejects_unsafe_or_undeclared_settings() {
    for (before, after) in [
        ("1250", "1249"),
        ("1250", "999"),
        (
            "measured_latency_ms = 250",
            "measured_latency_ms = 18446744073709551615",
        ),
        ("horizon_ms = 300000\ndelay", "horizon_ms = 300001\ndelay"),
        ("haircut_bps = 2500", "haircut_bps = 0"),
        ("haircut_bps = 2500", "haircut_bps = 10001"),
        ("window_ms = 10000", "window_ms = 0"),
        ("max_quote_gap_ms = 2000", "max_quote_gap_ms = 0"),
        ("max_source_age_ms = 1000", "max_source_age_ms = 0"),
        ("market = \"BTC\"", "market = \" BTC\""),
        ("bbo_ofi", "future_signal"),
        ("reversal", "unknown_direction"),
        ("feature = [", "other = ["),
        ("embargo_ms = 600000", "embargo_ms = 300000"),
        ("purged_walk_forward", "cpcv"),
        ("\"queue_probe\"", "\"wrong_control\""),
    ] {
        assert!(
            matches!(
                StudyDeclaration::from_toml(&STUDY.replace(before, after)),
                Err(StudyError::OrderFlow)
            ),
            "{before} -> {after}"
        );
    }
    assert!(StudyDeclaration::from_toml(&format!("{STUDY}\nundeclared = 1")).is_err());
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let json = study
        .canonical_json()
        .replace("\"haircut_bps\":", "\"undeclared\":");
    assert!(StudyDeclaration::from_json(json.as_bytes()).is_err());
}

#[test]
fn ledger_keeps_negative_outcomes_and_requires_every_cell() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lab.sqlite3");
    let artifacts = glitch_store::ArtifactStore::new(dir.path());
    let mut ledger = TrialLedger::open(&db, &artifacts, &study).unwrap();
    assert!(matches!(
        ledger.export_snapshot(1),
        Err(EvidenceError::MissingCells(6))
    ));
    let outcomes = [
        TrialOutcome::Rejected,
        TrialOutcome::Failed,
        TrialOutcome::Unavailable,
        TrialOutcome::Untestable,
        TrialOutcome::Rejected,
        TrialOutcome::Failed,
    ];
    for (cell, outcome) in study.cells().iter().zip(outcomes) {
        ledger.record(cell, outcome, 2).unwrap();
    }
    ledger.export_snapshot(3).unwrap();
    drop(ledger);
    let persisted = TrialLedger::read_only(&db, &study)
        .unwrap()
        .recorded_outcomes()
        .unwrap();
    for (cell, outcome) in study.cells().iter().zip(outcomes) {
        assert_eq!(persisted.get(cell), Some(&outcome));
    }
}
