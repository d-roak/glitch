use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use glitch_canon::{sha256_hex, sha256_parts};
use glitch_engine::contract::EngineResult;
use glitch_stats::metrics::{MetricContext, MetricError, MetricRegistry, ProviderSpec};
use glitch_store::{Record, Registry, Table};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CatalogError, DatasetCatalog, DatasetRecord, verify_file};

const DECLARATION: &str = "study_declaration_v1";
const CELL_EVENT: &str = "study_cell_v1";

#[derive(Debug, thiserror::Error)]
pub enum StudyError {
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Metrics(#[from] MetricError),
    #[error("expected a fresh study registry")]
    ExistingRegistry,
    #[error(transparent)]
    Registry(#[from] glitch_store::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("expected a study declaration at registry run {0}")]
    UnknownStudy(i64),
    #[error("a study requires at least one cell and unique nonempty cell IDs")]
    InvalidCells,
    #[error("evaluator identity must be a lowercase SHA-256 digest")]
    InvalidEvaluatorDigest,
    #[error("evaluator identity differs from the frozen declaration")]
    EvaluatorMismatch,
    #[error("dataset {dataset_id} changed after declaration")]
    DatasetChanged { dataset_id: String },
    #[error("study declaration timestamp does not match the registry row")]
    InvalidDeclarationTimestamp,
    #[error("invalid or out-of-order outcome at registry event {0}")]
    InvalidCheckpoint(i64),
    #[error("cell {0} returned an empty failure reason")]
    EmptyReason(String),
}

/// One explicitly declared combination of technique, split, costs, delay and control.
/// The evaluator owns the vocabulary and validation of its config.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub id: String,
    pub dataset: DatasetRecord,
    pub config: Value,
}

/// Local dataset and provenance paths, in that order. Paths never enter the registry.
pub type DatasetFiles = (PathBuf, PathBuf);

pub struct CellInput<'a> {
    pub cell: &'a Cell,
    pub data: &'a [u8],
    /// Lowercase hex SHA-256 digest suitable for seeding a deterministic evaluator.
    pub seed: &'a str,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    Completed { metrics: BTreeMap<String, Value> },
    Unavailable { reason: String },
    Untestable { reason: String },
}

impl Outcome {
    /// Build the versioned metrics payload for a checked engine run. The caller
    /// supplies the provider selection and equity unit from the study declaration.
    pub fn from_engine_result(
        registry: &MetricRegistry,
        specs: &[ProviderSpec],
        result: &EngineResult,
        context: &MetricContext<'_>,
    ) -> Result<Self, StudyError> {
        let report = registry.compute(specs, result, context)?;
        Ok(Self::Completed {
            metrics: BTreeMap::from([("engine_metrics_v1".into(), serde_json::to_value(report)?)]),
        })
    }

    fn valid(&self) -> bool {
        match self {
            Self::Completed { .. } => true,
            Self::Unavailable { reason } | Self::Untestable { reason } => !reason.trim().is_empty(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Declaration<C> {
    kind: String,
    pub(crate) cells: C,
    declared_at_ms: i64,
    pub(crate) evaluator_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CellEvent {
    kind: String,
    study_id: String,
    declaration_sha256: String,
    cell_id: String,
    seed: String,
    live_execution_eligible: bool,
    outcome: Outcome,
}

/// Persist a fixed list and return its registry ID. The timestamp is caller supplied.
pub fn declare_study(
    registry: &Registry,
    declared_at_ms: i64,
    evaluator_sha256: &str,
    cells: &[Cell],
) -> Result<i64, StudyError> {
    validate_cells(cells)?;
    validate_evaluator_digest(evaluator_sha256)?;
    let declaration = Declaration {
        kind: DECLARATION.into(),
        cells,
        declared_at_ms,
        evaluator_sha256: evaluator_sha256.into(),
    };
    Ok(registry.append(
        Table::Runs,
        declared_at_ms,
        &serde_json::to_value(declaration)?,
    )?)
}

/// Register local inputs, execute a new study and return the persisted event payloads.
pub fn run_new_study(
    registry_path: &Path,
    declared_at_ms: i64,
    evaluator_sha256: &str,
    cells: &[Cell],
    files: &BTreeMap<String, DatasetFiles>,
    evaluate: impl FnMut(CellInput<'_>) -> Outcome,
) -> Result<Vec<String>, StudyError> {
    let mut catalog = DatasetCatalog::default();
    for cell in cells {
        let id = cell.dataset.id();
        if let Some((data, provenance)) = files.get(id)
            && catalog.get(id).is_none()
        {
            catalog.register(cell.dataset.clone(), data, provenance)?;
        }
    }
    let registry = Registry::open_rw(registry_path)?;
    if !registry.records(Table::Runs)?.is_empty() {
        return Err(StudyError::ExistingRegistry);
    }
    let id = declare_study(&registry, declared_at_ms, evaluator_sha256, cells)?;
    run_study(&registry, id, evaluator_sha256, &catalog, files, evaluate)?;
    Ok(registry
        .records(Table::RunEvents)?
        .into_iter()
        .map(|record| record.payload_json)
        .collect())
}

/// Run pending cells sequentially. The evaluator must be offline and deterministic,
/// and use only the verified data and frozen configuration supplied to it.
/// Outcomes are terminal for this declaration, including unavailable and untestable ones.
pub fn run_study(
    registry: &Registry,
    study_id: i64,
    evaluator_sha256: &str,
    catalog: &DatasetCatalog,
    files: &BTreeMap<String, DatasetFiles>,
    mut evaluate: impl FnMut(CellInput<'_>) -> Outcome,
) -> Result<(), StudyError> {
    let run = registry
        .get(Table::Runs, study_id)?
        .ok_or(StudyError::UnknownStudy(study_id))?;
    let declaration = read_declaration(&run)?.ok_or(StudyError::UnknownStudy(study_id))?;
    if evaluator_sha256 != declaration.evaluator_sha256 {
        return Err(StudyError::EvaluatorMismatch);
    }
    let events = registry.records(Table::RunEvents)?;
    let mut tail = events.last().map(|row| row.id);
    let outcomes = read_outcomes(&run, &declaration, &events)?;
    preflight_datasets(&declaration.cells, catalog, files)?;
    let pending = declaration.cells.iter().skip(outcomes.len());
    let study_id = study_id.to_string();

    for cell in pending {
        let seed = seed(&run.payload_sha256, &cell.id);
        let outcome = match verified_data(cell, catalog, files) {
            Ok(data) => evaluate(CellInput {
                cell,
                data: &data,
                seed: &seed,
            }),
            Err(outcome) => outcome,
        };
        if !outcome.valid() {
            return Err(StudyError::EmptyReason(cell.id.clone()));
        }
        let event = CellEvent {
            kind: CELL_EVENT.into(),
            study_id: study_id.clone(),
            declaration_sha256: run.payload_sha256.clone(),
            cell_id: cell.id.clone(),
            seed,
            live_execution_eligible: false,
            outcome,
        };
        // Use the frozen declaration timestamp so retries do not introduce wall-clock data.
        tail = Some(registry.append_after(
            Table::RunEvents,
            tail,
            run.created_at_ms,
            &serde_json::to_value(event)?,
        )?);
    }
    Ok(())
}

pub(crate) fn read_declaration(run: &Record) -> Result<Option<Declaration<Vec<Cell>>>, StudyError> {
    let payload: Value = serde_json::from_str(&run.payload_json)?;
    if payload.get("kind").and_then(Value::as_str) != Some(DECLARATION) {
        return Ok(None);
    }
    let declaration: Declaration<Vec<Cell>> = serde_json::from_value(payload)?;
    validate_cells(&declaration.cells)?;
    validate_evaluator_digest(&declaration.evaluator_sha256)?;
    if declaration.declared_at_ms != run.created_at_ms {
        return Err(StudyError::InvalidDeclarationTimestamp);
    }
    Ok(Some(declaration))
}

pub(crate) fn read_outcomes(
    run: &Record,
    declaration: &Declaration<Vec<Cell>>,
    events: &[Record],
) -> Result<Vec<Outcome>, StudyError> {
    let study_id = run.id.to_string();
    let mut pending = declaration.cells.iter();
    let mut outcomes = Vec::new();
    for row in events {
        let payload: Value = serde_json::from_str(&row.payload_json)?;
        if payload.get("kind").and_then(Value::as_str) != Some(CELL_EVENT)
            || payload.get("study_id").and_then(Value::as_str) != Some(&study_id)
        {
            continue;
        }
        let event: CellEvent = serde_json::from_value(payload)?;
        let cell = pending
            .next()
            .ok_or(StudyError::InvalidCheckpoint(row.id))?;
        if event.declaration_sha256 != run.payload_sha256
            || event.cell_id != cell.id
            || event.seed != seed(&run.payload_sha256, &cell.id)
            || event.live_execution_eligible
            || !event.outcome.valid()
            || row.created_at_ms != run.created_at_ms
        {
            return Err(StudyError::InvalidCheckpoint(row.id));
        }
        outcomes.push(event.outcome);
    }
    Ok(outcomes)
}

fn validate_cells(cells: &[Cell]) -> Result<(), StudyError> {
    let mut ids = BTreeSet::new();
    if cells.is_empty()
        || cells
            .iter()
            .any(|cell| cell.id.trim().is_empty() || !ids.insert(&cell.id))
    {
        return Err(StudyError::InvalidCells);
    }
    Ok(())
}

pub(crate) fn validate_evaluator_digest(digest: &str) -> Result<(), StudyError> {
    if digest.len() == 64
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        Ok(())
    } else {
        Err(StudyError::InvalidEvaluatorDigest)
    }
}

fn seed(declaration_digest: &str, cell_id: &str) -> String {
    sha256_parts([
        b"glitch-study-cell-v1\0".as_slice(),
        declaration_digest.as_bytes(),
        cell_id.as_bytes(),
    ])
}

fn preflight_datasets(
    cells: &[Cell],
    catalog: &DatasetCatalog,
    files: &BTreeMap<String, DatasetFiles>,
) -> Result<(), StudyError> {
    let mut verified = BTreeSet::new();
    for cell in cells {
        let id = cell.dataset.id();
        let Some(record) = catalog.get(id) else {
            continue;
        };
        let changed = || StudyError::DatasetChanged {
            dataset_id: id.into(),
        };
        if record != &cell.dataset {
            return Err(changed());
        }
        if let Some((data, provenance)) = files.get(id)
            && verified.insert(id)
        {
            for (path, hash) in [
                (data, record.content_sha256()),
                (provenance, record.provenance_sha256()),
            ] {
                match verify_file(path, hash) {
                    Err(CatalogError::HashMismatch { .. }) => return Err(changed()),
                    // The cell binding records unavailable or unreadable inputs.
                    Ok(())
                    | Err(
                        CatalogError::MissingFile(_)
                        | CatalogError::NotRegularFile(_)
                        | CatalogError::Read { .. },
                    ) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }
    Ok(())
}

fn verified_data(
    cell: &Cell,
    catalog: &DatasetCatalog,
    files: &BTreeMap<String, DatasetFiles>,
) -> Result<Vec<u8>, Outcome> {
    let id = cell.dataset.id();
    let unavailable = |reason: &str| Outcome::Unavailable {
        reason: reason.into(),
    };
    let untestable = |reason: &str| Outcome::Untestable {
        reason: reason.into(),
    };
    let record = catalog
        .get(id)
        .ok_or_else(|| unavailable("dataset_not_registered"))?;
    if record != &cell.dataset {
        return Err(untestable("catalog_record_mismatch"));
    }
    let (data, provenance) = files
        .get(id)
        .ok_or_else(|| unavailable("dataset_paths_missing"))?;
    let read_error = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => unavailable("content_missing"),
        _ => untestable("content_unreadable"),
    };
    if !fs::metadata(data).map_err(read_error)?.is_file() {
        return Err(untestable("content_not_regular_file"));
    }
    let bytes = fs::read(data).map_err(read_error)?;
    if sha256_hex(&bytes) != record.content_sha256() {
        return Err(untestable("content_hash_mismatch"));
    }
    verify_file(provenance, record.provenance_sha256()).map_err(|error| match error {
        CatalogError::MissingFile(_) => unavailable("provenance_missing"),
        CatalogError::HashMismatch { .. } => untestable("provenance_hash_mismatch"),
        _ => untestable("provenance_unreadable"),
    })?;
    Ok(bytes)
}
