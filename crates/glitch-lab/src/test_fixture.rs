use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use glitch_canon::sha256_hex;
use glitch_store::{ArtifactStore, Registry};
use serde_json::{Value, json};

use crate::{
    Cell, DatasetCatalog, Outcome, declare_study,
    evidence::{
        EvidenceError, Idea, InspectionLedger, TrialLedger, TrialOutcome, Window, append_gate,
        reserve_gate,
    },
    run_study,
    study::StudyDeclaration,
    viewer::ViewerError,
};

pub(crate) const REGISTRY: &str = "registry.sqlite3";
pub(crate) const COMPARISON: &str = "comparison.json";
pub(crate) const SERIES_ARCHIVE: &str = "series-archive.json";
pub(crate) const MAKER_COMPETITION: &str = "maker-competition.json";

pub(crate) fn seed(root: &Path) -> Result<PathBuf, ViewerError> {
    fs::create_dir(root)?;
    for (name, bytes) in [
        (
            COMPARISON,
            include_str!("../tests/fixtures/lab/comparison.json"),
        ),
        (
            SERIES_ARCHIVE,
            include_str!("../tests/fixtures/lab/series-archive.json"),
        ),
        (
            MAKER_COMPETITION,
            include_str!("../tests/fixtures/lab/maker-competition.json"),
        ),
    ] {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(name))?
            .write_all(bytes.as_bytes())?;
    }
    let db = root.join(REGISTRY);
    let mut registry = Registry::open_rw(&db)?;
    populate(root, &db, &mut registry)?;
    Ok(db)
}

const METRICS: &[u8] = include_bytes!("../tests/fixtures/lab/paper-metrics.json");
const PROVENANCE: &[u8] = b"{\"source\":\"fixture-paper\",\"synthetic\":true}\n";
const STUDY: &str = include_str!("../tests/fixtures/lab/study.toml");

const SOURCE: &str = "fixture-paper";

pub(crate) fn evaluator_hash() -> String {
    sha256_hex(include_bytes!("test_fixture.rs"))
}

fn populate(dir: &Path, db: &Path, registry: &mut Registry) -> Result<(), ViewerError> {
    let study = StudyDeclaration::from_toml(STUDY).map_err(EvidenceError::from)?;
    let metrics: BTreeMap<String, Value> = serde_json::from_slice(METRICS)?;
    let source = dir.join("paper-metrics.json");
    let provenance = dir.join("provenance.json");
    for (path, bytes) in [
        (source.clone(), METRICS),
        (provenance.clone(), PROVENANCE),
        (dir.join("study.toml"), STUDY.as_bytes()),
    ] {
        fs::File::create_new(path)?.write_all(bytes)?;
    }

    let dataset = serde_json::from_value(json!({
        "id": SOURCE,
        "content_sha256": sha256_hex(METRICS),
        "provenance_sha256": sha256_hex(PROVENANCE),
        "coverage_start_ms": 1000,
        "coverage_end_ms": 1400,
    }))?;
    let mut catalog = DatasetCatalog::default();
    catalog.register(dataset, &source, &provenance)?;
    let dataset = catalog
        .get(SOURCE)
        .ok_or_else(|| crate::CatalogError::UnknownId(SOURCE.into()))?
        .clone();
    let cells = ["depth_filter", "missing_depth"].map(|id| Cell {
        id: id.into(),
        dataset: dataset.clone(),
        config: json!({"engine": "fixture-paper-v1", "candidate": id}),
    });
    let evaluator_hash = evaluator_hash();
    let id = declare_study(registry, 900, &evaluator_hash, &cells)?;
    run_study(
        registry,
        id,
        &evaluator_hash,
        &catalog,
        &[(SOURCE.into(), (source, provenance))].into(),
        |input| {
            if input.cell.id == "depth_filter" {
                Outcome::Completed {
                    metrics: metrics.clone(),
                }
            } else {
                Outcome::Unavailable {
                    reason: "Synthetic depth archive omitted for this candidate".into(),
                }
            }
        },
    )?;

    let mut inspections = InspectionLedger::open(db, "fixture")?;
    inspections.read(&Window::new(SOURCE, 1000, 1280)?, 1400)?;
    let holdout = Window::new(SOURCE, 1280, 1400)?;
    inspections.seal(&holdout, 1401)?;
    inspections.unseal(&holdout, "fixture", 1402)?;

    let idea = Idea {
        id: "mock-depth-filter".into(),
        run: "Synthetic depth research".into(),
        hypothesis: "Filtering shallow books may reduce execution costs.".into(),
        rationale: "Thin depth increases simulated price impact.".into(),
        failure_mode: "The filtered sample may be too small to evaluate.".into(),
        proposer_model: Some("synthetic-proposer".into()),
        knowledge_cutoff: Some(1038),
    };
    idea.write(&study, registry, 1403)?;
    reserve_gate(registry, study.sha256(), 1404, 0)?;
    append_gate(
        registry,
        study.sha256(),
        1405,
        json!({"status": "FAIL", "gates": {
            "sample_size": {"status": "FAIL", "value": 2, "reason": "Below 100 round trips"},
            "costs": {"status": "FAIL", "reason": "Negative net return under stressed costs"},
            "unseen_data": {"status": "UNTESTABLE", "reason": "Synthetic holdout only"}
        }}),
    )?;
    let artifact_dir = dir.join("artifacts");
    fs::create_dir(&artifact_dir)?;
    let artifacts = ArtifactStore::new(artifact_dir);
    let mut ledger = TrialLedger::open(db, &artifacts, &study)?;
    for (cell, outcome) in study
        .cells()
        .iter()
        .zip([TrialOutcome::Rejected, TrialOutcome::Unavailable])
    {
        ledger.record(cell, outcome, 1406)?;
    }
    let snapshot = ledger.export_snapshot(1407)?;
    fs::File::create_new(dir.join("trial-audit.json"))?.write_all(snapshot.as_bytes())?;
    Ok(())
}
