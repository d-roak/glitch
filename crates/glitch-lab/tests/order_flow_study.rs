#![allow(clippy::unwrap_used, clippy::float_arithmetic)]

use glitch_lab::{
    evidence::{EvidenceError, TrialLedger, TrialOutcome},
    study::{StudyDeclaration, StudyError},
};

const STUDY: &str = include_str!("fixtures/order-flow.toml");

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

fn with_replay(study: &str, digest: &str, decisions: &str) -> String {
    format!(
        "{study}\n[[order_flow.archives]]\nsummary_sha256 = \"{digest}\"\ndecision_ms = {decisions}\n"
    )
}

#[test]
fn rejects_invalid_frozen_archive_schedules() {
    let digest = "a".repeat(64);
    for decisions in ["[]", "[11249]", "[12000, 12000]", "[15000, 12000]"] {
        assert!(StudyDeclaration::from_toml(&with_replay(STUDY, &digest, decisions)).is_err());
    }
    assert!(StudyDeclaration::from_toml(&with_replay(STUDY, "bad", "[12000]")).is_err());
    let first = with_replay(STUDY, &digest, "[12500]");
    assert!(StudyDeclaration::from_toml(&with_replay(&first, &digest, "[15000]")).is_err());
    assert!(StudyDeclaration::from_toml(&with_replay(&first, &"b".repeat(64), "[12500]")).is_err());
    assert!(StudyDeclaration::from_toml(&format!("{first}unexpected = true")).is_err());
    let oversized = format!("{:?}", (12000..12033).collect::<Vec<_>>());
    assert!(StudyDeclaration::from_toml(&with_replay(STUDY, &digest, &oversized)).is_err());
    let both = with_replay(&first, &"b".repeat(64), "[12501]");
    assert_eq!(
        StudyDeclaration::from_toml(&both)
            .unwrap()
            .order_flow()
            .unwrap()
            .archive_digests()
            .collect::<Vec<_>>(),
        [digest.clone(), "b".repeat(64)]
    );
    let first = StudyDeclaration::from_toml(&first).unwrap();
    let second = StudyDeclaration::from_toml(&with_replay(STUDY, &digest, "[12501]")).unwrap();
    assert_ne!(first.sha256(), second.sha256());
}

#[test]
fn freezes_whole_bin_folds_and_purges_training_bins_at_label_overlap() {
    // The third occupied bin spans an archive boundary. The last
    // label in the second bin closes exactly at the start of the first test bin.
    let first = with_replay(STUDY, &"a".repeat(64), "[100000, 700000, 900000, 1400000]");
    let both = with_replay(&first, &"b".repeat(64), "[1500000, 2600000]");
    let study = StudyDeclaration::from_toml(&both).unwrap();
    let plan = study.order_flow_split_plan().unwrap();
    assert_eq!(plan.folds.len(), 2);
    let first = plan.folds.first().unwrap();
    let second = plan.folds.get(1).unwrap();
    assert_eq!(first.train, std::iter::once(0..1).collect::<Vec<_>>());
    assert_eq!(first.test, std::iter::once(3..5).collect::<Vec<_>>());
    assert_eq!(second.train, std::iter::once(0..5).collect::<Vec<_>>());
    assert_eq!(second.test, std::iter::once(5..6).collect::<Vec<_>>());
}

#[test]
fn missing_or_insufficient_frozen_schedule_is_untestable() {
    for input in [
        STUDY.to_owned(),
        with_replay(STUDY, &"a".repeat(64), "[100000, 110000, 120000, 130000]"),
    ] {
        let study = StudyDeclaration::from_toml(&input).unwrap();
        assert!(study.order_flow_split_plan().is_err());
    }
}

#[test]
fn keeps_fold_when_purging_removes_all_training_rows() {
    let input = with_replay(
        STUDY,
        &"a".repeat(64),
        "[599999, 1199999, 1200000, 1800000]",
    )
    .replace("initial_train_groups = 2", "initial_train_groups = 1")
    .replace(
        "max_label_horizon_ms = 300000",
        "max_label_horizon_ms = 600000",
    )
    .replace("horizon_ms = 300000", "horizon_ms = 600000");
    let study = StudyDeclaration::from_toml(&input).unwrap();
    let plan = study.order_flow_split_plan().unwrap();
    assert_eq!(plan.folds.len(), 3);
    let first = plan.folds.first().unwrap();
    let second = plan.folds.get(1).unwrap();
    assert!(first.train.is_empty());
    assert_eq!(first.test, std::iter::once(1..2).collect::<Vec<_>>());
    assert_eq!(second.train, std::iter::once(0..1).collect::<Vec<_>>());
}
