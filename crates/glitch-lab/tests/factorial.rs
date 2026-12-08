#![allow(clippy::unwrap_used)]

use std::{fs, process::Command};

use glitch_lab::study::{StudyDeclaration, StudyError};

const PLAN: &str = r#"
id = "binary-study"
splitter = "chronological"
cost_cases = ["base", "stress"]
delays = ["0", "1"]
controls = ["flat"]
thresholds = { min_trades = "30" }

[factorial]
trial_layers = ["probability", "sizing"]
max_cells = 64

[grid]
market = ["BTC", "ETH"]
window = ["early", "late"]
band = ["low", "high"]

[layers.probability]
primary = "trend"
challengers = ["breakout"]
guards = ["bounds"]

[layers.sizing]
primary = "small"
challengers = ["large"]
guards = []
"#;

#[test]
fn expands_only_trial_axes_and_keeps_canonical_round_trip() {
    let study = StudyDeclaration::from_toml(PLAN).unwrap();
    assert_eq!(study.declared_trial_count(), 32);
    let expected: Vec<_> = ["high", "low"]
        .into_iter()
        .flat_map(|band| {
            ["BTC", "ETH"].into_iter().flat_map(move |market| {
                ["breakout", "trend"]
                    .into_iter()
                    .flat_map(move |probability| {
                        ["large", "small"].into_iter().flat_map(move |sizing| {
                            ["early", "late"].into_iter().map(move |window| {
                                [
                                    ("band", band),
                                    ("market", market),
                                    ("probability", probability),
                                    ("sizing", sizing),
                                    ("window", window),
                                ]
                                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                                .into_iter()
                                .collect()
                            })
                        })
                    })
            })
        })
        .collect();
    assert_eq!(study.cells(), expected);
    let restored = StudyDeclaration::from_json(study.canonical_json().as_bytes()).unwrap();
    assert_eq!(restored.sha256(), study.sha256());
    assert_eq!(restored.cells(), study.cells());
}

#[test]
fn rejects_ambiguous_grid_and_limits() {
    let parse = |from, to| StudyDeclaration::from_toml(&PLAN.replace(from, to));
    assert!(matches!(
        parse("max_cells = 64", "max_cells = 31"),
        Err(StudyError::CellLimit {
            actual: 32,
            limit: 31
        })
    ));
    assert!(matches!(
        parse("market =", "probability ="),
        Err(StudyError::LayerAxisCollision(_))
    ));
    assert!(matches!(
        parse(
            "\"probability\", \"sizing\"",
            "\"probability\", \"probability\""
        ),
        Err(StudyError::InvalidTrialLayer(_))
    ));
    assert!(matches!(
        parse("\"probability\", \"sizing\"", "\"probability\", \"risk\""),
        Err(StudyError::InvalidTrialLayer(_))
    ));
    assert!(matches!(
        parse("\"probability\", \"sizing\"", "\"probability\""),
        Err(StudyError::UncountedChallengers(_))
    ));
    assert!(matches!(
        parse("primary = \"trend\"", "primary = [\"trend\", \"other\"]"),
        Err(StudyError::Toml(_))
    ));
    assert!(matches!(
        parse("max_cells = 64", "max_cells = 64\nunknown = true"),
        Err(StudyError::Toml(_))
    ));
}

#[test]
fn declare_prints_count_and_freezes_id() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("study.toml");
    let registry = directory.path().join("registry.sqlite3");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_glitch-lab"))
            .arg("declare")
            .arg(&path)
            .arg(&registry)
            .arg(directory.path())
            .output()
            .unwrap()
    };
    fs::write(&path, PLAN).unwrap();
    let first = run();
    assert!(first.status.success(), "{:?}", first);
    assert!(String::from_utf8_lossy(&first.stdout).contains("n_declared = 32"));
    assert_eq!(run().stdout, first.stdout);
    let larger = PLAN.replace("market =", "block = [\"A\", \"B\"]\nmarket =");
    fs::write(&path, &larger).unwrap();
    let conflict = run();
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("use a new study id"));
    fs::write(&path, larger.replace("binary-study", "larger-study")).unwrap();
    let second = run();
    assert!(second.status.success(), "{:?}", second);
    assert!(String::from_utf8_lossy(&second.stdout).contains("n_declared = 64"));
}

#[test]
fn guards_are_frozen_outside_cell_identity() {
    let study = StudyDeclaration::from_toml(PLAN).unwrap();
    let revised =
        StudyDeclaration::from_toml(&PLAN.replace("\"bounds\"", "\"other_bounds\"")).unwrap();
    assert_eq!(study.cells(), revised.cells());
    assert_ne!(study.sha256(), revised.sha256());
}

#[test]
fn sensitivities_and_supplements_cannot_inflate_factorial_counts() {
    let costs = PLAN.replace("market =", "costs =");
    assert!(matches!(
        StudyDeclaration::from_toml(&costs),
        Err(StudyError::NonTrialAxis(axis)) if axis == "costs"
    ));
    let supplemental = format!("supplemental = [{{market = \"SOL\"}}]\n{PLAN}");
    assert!(matches!(
        StudyDeclaration::from_toml(&supplemental),
        Err(StudyError::FactorialSupplement)
    ));
    let count = format!("declared_trials = 31\n{PLAN}");
    assert!(matches!(
        StudyDeclaration::from_toml(&count),
        Err(StudyError::TrialCount {
            actual: 32,
            declared: 31
        })
    ));
}

#[test]
fn publication_uses_first_clock_and_preserves_canonical_bytes() {
    use glitch_canon::FixedClock;
    use glitch_lab::declaration::publish;
    use glitch_store::{ArtifactStore, Registry, Table};

    let directory = tempfile::tempdir().unwrap();
    let registry = directory.path().join("registry.sqlite3");
    let artifacts = ArtifactStore::new(directory.path());
    let study = StudyDeclaration::from_toml(PLAN).unwrap();
    for wall_ms in [123, 456] {
        let clock = FixedClock {
            wall_ms,
            monotonic_ms: 0,
        };
        assert_eq!(publish(&registry, &artifacts, &study, &clock).unwrap(), 123);
    }
    let rows = Registry::open_ro(&registry)
        .unwrap()
        .records(Table::Artifacts)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        artifacts.get(study.sha256()).unwrap(),
        study.canonical_json().as_bytes()
    );
}
