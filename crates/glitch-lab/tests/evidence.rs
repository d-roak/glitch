#![allow(clippy::expect_used)]

use glitch_lab::evidence::{
    Access, Badge, EvidenceError, InspectionLedger, TrialLedger, TrialOutcome, Window, badge,
};
use glitch_lab::study::{StudyDeclaration, StudyError};

const STUDY: &str = r#"
id = "test"
declared_trials = 2
inherited_trials = 3
splitter = "chronological"
cost_cases = ["base", "stress"]
delays = ["next open"]
controls = ["cash"]
[thresholds]
drawdown = "0.05"
[grid]
market = ["BTC", "ETH"]
[layers.probability]
primary = "reference"
challengers = []
guards = []
"#;

#[test]
fn freezes_grid_and_logs_missing_cells() {
    let study = StudyDeclaration::from_toml(STUDY).expect("declaration");
    assert_eq!(study.declared_trial_count(), 2);
    assert!(matches!(
        StudyDeclaration::from_toml(&STUDY.replace("declared_trials = 2", "declared_trials = 1")),
        Err(StudyError::TrialCount { .. })
    ));
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("lab.sqlite3");
    let artifacts = glitch_store::ArtifactStore::new(dir.path());
    let mut ledger = TrialLedger::open(&path, &artifacts, &study).expect("ledger");
    let [btc, eth] = study.cells() else {
        unreachable!("two cells");
    };
    ledger
        .record(btc, TrialOutcome::Rejected, 1)
        .expect("first row");
    assert!(matches!(
        ledger.export_snapshot(2),
        Err(EvidenceError::MissingCells(_))
    ));
    drop(ledger);
    let mut ledger = TrialLedger::open(&path, &artifacts, &study).expect("reopen");
    ledger
        .record(eth, TrialOutcome::Unavailable, 3)
        .expect("second row");
    let export = ledger.export_snapshot(4).expect("complete");
    assert!(export.contains("missing_cells"));
    assert!(export.contains("\"raw_n\":2"));
    assert!(export.contains("\"inherited_trials\":3"));
    assert_eq!(export, ledger.export_snapshot(5).expect("repeat export"));
}

#[test]
fn one_read_survives_reopen_and_all_denials_are_retained() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("lab.sqlite3");
    let window = Window::new("source", 10, 20).expect("window");
    let overlap = Window::new("source", 19, 25).expect("overlap");
    {
        let mut ledger = InspectionLedger::open(&path, "owner").expect("ledger");
        ledger.seal(&window, 1).expect("seal");
        assert!(matches!(
            ledger.read(&overlap, 2),
            Err(EvidenceError::Sealed)
        ));
        assert!(matches!(
            ledger.unseal(&window, "runner", 3),
            Err(EvidenceError::OwnerRequired)
        ));
        ledger.unseal(&window, "owner", 4).expect("unseal");
        assert_eq!(ledger.read(&window, 5).expect("read"), Access::Holdout);
    }
    let mut ledger = InspectionLedger::open(&path, "owner").expect("reopen");
    assert!(matches!(
        ledger.read(&window, 6),
        Err(EvidenceError::AlreadyRead)
    ));
    assert!(matches!(
        ledger.seal(&overlap, 7),
        Err(EvidenceError::AlreadySealed)
    ));
    assert_eq!(ledger.events().expect("events").len(), 7);
}

#[test]
fn prospectivity_requires_future_holdout_and_matching_code() {
    assert_eq!(badge("v1", "v2", false, Some(11), 10).0, Badge::Stale);
    assert_eq!(badge("v1", "v1", true, Some(11), 10).0, Badge::Synthetic);
    assert_eq!(badge("v1", "v1", false, Some(10), 10).0, Badge::Exploratory);
    assert_eq!(badge("v1", "v1", false, Some(11), 10).0, Badge::Prospective);
}

#[test]
fn historical_trial_names_and_counts_match_both_ledgers() {
    use std::collections::BTreeMap;

    let batch = include_str!("../../../docs/experiments/strategy-batch-001-ledger.md");
    let replication = include_str!("../../../docs/experiments/replication-001-ledger.md");
    let mut candidate = "";
    let batch_rows: BTreeMap<_, _> = batch
        .lines()
        .filter_map(|line| {
            if let Some(name) = line.strip_prefix("## ") {
                candidate = name;
            }
            let columns = line.strip_prefix("| ")?.strip_suffix(" |")?;
            let [market, _, _, _, _, _, _, _, _, _, _, status] =
                columns.split(" | ").collect::<Vec<_>>().try_into().ok()?;
            let outcome = match status {
                "no" => TrialOutcome::Rejected,
                "yes" => TrialOutcome::Passed,
                _ => return None,
            };
            Some((cell(market, candidate), outcome))
        })
        .collect();
    let replication_rows: BTreeMap<_, _> = replication
        .lines()
        .filter_map(|line| {
            let columns = line.strip_prefix("| ")?.strip_suffix(" |")?;
            let [market, candidate, _, _, _, _, status] =
                columns.split(" | ").collect::<Vec<_>>().try_into().ok()?;
            let outcome = match status {
                "rejected" => TrialOutcome::Rejected,
                "unavailable" => TrialOutcome::Unavailable,
                "untestable" => TrialOutcome::Untestable,
                "pass" | "lead" => TrialOutcome::Passed,
                _ => return None,
            };
            Some((cell(market, candidate), outcome))
        })
        .collect();
    for (plan, rows, expected_n) in [
        (
            include_str!("../../../docs/experiments/strategy-batch-001-trial-plan.toml"),
            batch_rows,
            140,
        ),
        (
            include_str!("../../../docs/experiments/replication-001-trial-plan.toml"),
            replication_rows,
            42,
        ),
    ] {
        let study = StudyDeclaration::from_toml(plan).expect("historical transcription");
        assert_eq!(study.declared_trial_count(), expected_n);
        assert_eq!(study.cells().len(), rows.len());
        for cell in study.cells() {
            assert!(rows.contains_key(cell), "missing {cell:?}");
        }
        let restored = StudyDeclaration::from_json(study.canonical_json().as_bytes())
            .expect("JSON round trip");
        assert_eq!(study.sha256(), restored.sha256());

        let dir = tempfile::tempdir().expect("tempdir");
        let artifacts = glitch_store::ArtifactStore::new(dir.path());
        let mut forward =
            TrialLedger::open(&dir.path().join("forward.sqlite3"), &artifacts, &study)
                .expect("forward");
        let mut reverse =
            TrialLedger::open(&dir.path().join("reverse.sqlite3"), &artifacts, &study)
                .expect("reverse");
        for (cell, outcome) in &rows {
            forward.record(cell, *outcome, 1).expect("forward record");
        }
        for (cell, outcome) in rows.iter().rev() {
            reverse.record(cell, *outcome, 1).expect("reverse record");
        }
        assert_eq!(
            forward.export_snapshot(2).expect("forward export"),
            reverse.export_snapshot(2).expect("reverse export")
        );
    }

    fn cell(market: &str, candidate: &str) -> glitch_lab::study::Cell {
        [
            ("market".to_owned(), market.to_owned()),
            ("candidate".to_owned(), candidate.to_owned()),
        ]
        .into()
    }
}

#[test]
fn rejects_duplicate_axes_values_and_accounting_alternatives() {
    assert!(matches!(
        StudyDeclaration::from_toml(&STUDY.replace("\"ETH\"", "\"BTC\"")),
        Err(StudyError::InvalidValues(_))
    ));
    assert!(matches!(
        StudyDeclaration::from_toml(
            &STUDY
                .replace("layers.probability", "layers.accounting")
                .replace("challengers = []", "challengers = [\"alternative\"]")
        ),
        Err(StudyError::AccountingAlternatives)
    ));
    assert!(StudyDeclaration::from_toml(&STUDY.replace("primary = ", "priimary = ")).is_err());
}

#[test]
fn concurrent_holdout_reads_grant_at_most_one_access() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("lab.sqlite3");
    let window = Window::new("source", 10, 20).expect("window");
    let adjacent = Window::new("source", 20, 21).expect("adjacent");
    let mut first = InspectionLedger::open(&path, "owner").expect("first connection");
    let mut second = InspectionLedger::open(&path, "owner").expect("second connection");
    assert_eq!(
        first.read(&adjacent, 1).expect("exploratory read"),
        Access::Exploratory
    );
    assert!(matches!(
        first.seal(&adjacent, 2),
        Err(EvidenceError::PreviouslyInspected)
    ));
    first.seal(&window, 3).expect("seal adjacent window");
    first.unseal(&window, "owner", 4).expect("unseal");
    let barrier = std::sync::Barrier::new(2);
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            barrier.wait();
            first.read(&window, 5)
        });
        let b = scope.spawn(|| {
            barrier.wait();
            second.read(&window, 5)
        });
        (
            a.join().expect("first reader"),
            b.join().expect("second reader"),
        )
    });
    let results = [a, b];
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, Ok(Access::Holdout)))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, Err(EvidenceError::AlreadyRead)))
            .count(),
        1
    );
}
