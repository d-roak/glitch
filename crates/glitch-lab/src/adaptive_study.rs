//! Durable trial accounting for offline synthetic adaptive probability forecasts.
#![allow(clippy::disallowed_types)] // Probabilities and score diagnostics use binary64.

use std::{collections::BTreeMap, fmt::Display, path::Path};

use glitch_stats::{
    adaptive_replay::{Learner, Observation},
    adaptive_scoring,
    adaptive_trials::{Declaration, TrialError},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Cell, CellInput, DatasetFiles, DatasetRecord, Outcome, StudyError, run_new_study};

const REPORT_KEY: &str = "synthetic_adaptive_v1";

pub struct StudyInput<'a> {
    pub registry_path: &'a Path,
    pub declared_at_ms: i64,
    pub evaluator_sha256: &'a str,
    pub dataset: &'a DatasetRecord,
    pub files: &'a DatasetFiles,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Trial(#[from] TrialError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Study(#[from] StudyError),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CellConfig<P> {
    scoring: adaptive_scoring::Config,
    parameters: P,
}

/// Freeze all variants in a new Lab registry before running any learner.
/// The caller supplies synthetic fixture bytes, their provenance, and a digest
/// covering the evaluator and factory. Use strict feature and parameter schemas.
/// The factory must initialize fresh state using only the frozen parameters.
/// Each variant replays the same decisions and release times.
pub fn run_synthetic<P, F, M, E>(
    input: StudyInput<'_>,
    declaration: Declaration<P>,
    mut build: impl FnMut(&P) -> Result<M, E>,
) -> Result<Vec<String>, Error>
where
    P: Serialize + DeserializeOwned,
    F: DeserializeOwned,
    M: Learner<F, bool, Prediction = f64>,
    M::Error: Display,
    E: Display,
{
    declaration.validate()?;
    let cells = declaration
        .trials
        .into_iter()
        .map(|trial| {
            Ok(Cell {
                id: trial.id,
                dataset: input.dataset.clone(),
                config: serde_json::to_value(CellConfig {
                    scoring: declaration.scoring.clone(),
                    parameters: trial.parameters,
                })?,
            })
        })
        .collect::<Result<Vec<_>, serde_json::Error>>()?;
    Ok(run_new_study(
        input.registry_path,
        input.declared_at_ms,
        input.evaluator_sha256,
        &cells,
        &BTreeMap::from([(input.dataset.id().to_owned(), input.files.clone())]),
        |cell| match evaluate(cell, &mut build) {
            Ok(report) => Outcome::Completed {
                metrics: BTreeMap::from([(REPORT_KEY.to_owned(), report)]),
            },
            Err(reason) => Outcome::Untestable { reason },
        },
    )?)
}

fn evaluate<P, F, M, E>(
    input: CellInput<'_>,
    build: impl FnOnce(&P) -> Result<M, E>,
) -> Result<serde_json::Value, String>
where
    P: DeserializeOwned,
    F: DeserializeOwned,
    M: Learner<F, bool, Prediction = f64>,
    M::Error: Display,
    E: Display,
{
    let config: CellConfig<P> =
        serde_json::from_value(input.cell.config.clone()).map_err(|error| error.to_string())?;
    let rows: Vec<Observation<F, bool>> =
        serde_json::from_slice(input.data).map_err(|error| error.to_string())?;
    let coverage = input.cell.dataset.coverage_ms();
    let covered = |time| u64::try_from(time).is_ok_and(|time| coverage.contains(&time));
    if !u64::try_from(config.scoring.cutoff_ms)
        .is_ok_and(|cutoff| coverage.start < cutoff && cutoff <= coverage.end)
    {
        return Err("scoring cutoff outside dataset coverage".into());
    }
    for (index, row) in rows.iter().enumerate() {
        if !covered(row.decision_ms)
            || row
                .released
                .as_ref()
                .is_some_and(|label| !covered(label.at_ms))
        {
            return Err(format!(
                "decision or label release outside dataset coverage at row {index}"
            ));
        }
    }
    let learner =
        build(&config.parameters).map_err(|error| format!("initialization failed: {error}"))?;
    let report = adaptive_scoring::evaluate(&config.scoring, learner, &rows)
        .map_err(|error| format!("scoring failed: {error}"))?;
    serde_json::to_value(report).map_err(|error| error.to_string())
}
