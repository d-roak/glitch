//! Ledger-backed time-series drift diagnostic for one synthetic binary series.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless forecast statistics.

use std::{collections::BTreeMap, ops::Range, path::Path};

use glitch_stats::{
    relative_drift::ReturnWindow,
    time_series_drift::{Scale, TRIALS, Trial, feature, window_return},
    validation,
};
use serde::{Deserialize, Serialize};

pub use crate::bar_drift_study::Config;
use crate::{
    Cell, CellInput, DatasetFiles, DatasetRecord, Outcome, StudyError,
    bar_drift_study::{ScoreFormat, Scores, brier, plan_fixture},
    run_new_study,
};

const REPORT_KEY: &str = "synthetic_time_series_drift_v1";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CellConfig {
    split: Config,
    trial: Trial,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    decision_ms: u64,
    label_available_ms: u64,
    up: bool,
    hour1: Option<ReturnWindow>,
    hour4: Option<ReturnWindow>,
}

impl Row {
    fn window(&self, trial: Trial, coverage: &Range<u64>) -> Result<ReturnWindow, String> {
        match trial {
            Trial::Hours1Positive | Trial::Hours1Negative => self.hour1,
            Trial::Hours4Positive | Trial::Hours4Negative => self.hour4,
        }
        .filter(|window| coverage.contains(&window.start_ms))
        .ok_or_else(|| format!("missing or out-of-coverage window at {}", self.decision_ms))
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub trial: Trial,
    pub score_format: ScoreFormat,
    pub folds: Vec<FoldReport>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoldReport {
    pub cutoff_ms: u64,
    pub train_rows: usize,
    pub test_rows: usize,
    pub scale_through_ms: u64,
    pub sigma: f64,
    pub result: Scores,
}

/// Declare both signs of both horizons before fitting on the verified fixture.
pub fn run(
    registry_path: &Path,
    declared_at_ms: i64,
    evaluator_sha256: &str,
    dataset: &DatasetRecord,
    files: &DatasetFiles,
    config: Config,
) -> Result<Vec<String>, StudyError> {
    let cells = TRIALS
        .into_iter()
        .map(|trial| {
            let name = serde_json::from_value::<String>(serde_json::to_value(trial)?)?;
            Ok(Cell {
                id: format!("{REPORT_KEY}/{name}"),
                dataset: dataset.clone(),
                config: serde_json::to_value(CellConfig {
                    split: config,
                    trial,
                })?,
            })
        })
        .collect::<Result<Vec<_>, serde_json::Error>>()?;
    run_new_study(
        registry_path,
        declared_at_ms,
        evaluator_sha256,
        &cells,
        &BTreeMap::from([(dataset.id().to_owned(), files.clone())]),
        |input| match evaluate(input)
            .and_then(|report| serde_json::to_value(report).map_err(|error| error.to_string()))
        {
            Ok(report) => Outcome::Completed {
                metrics: BTreeMap::from([(REPORT_KEY.to_owned(), report)]),
            },
            Err(reason) => Outcome::Untestable { reason },
        },
    )
}

fn evaluate(input: CellInput<'_>) -> Result<Report, String> {
    let config: CellConfig =
        serde_json::from_value(input.cell.config.clone()).map_err(|error| error.to_string())?;
    let rows: Vec<Row> = serde_json::from_slice(input.data).map_err(|error| error.to_string())?;
    let coverage = input.cell.dataset.coverage_ms();
    let plan = plan_fixture(
        config.split,
        &coverage,
        rows.iter()
            .map(|row| (row.decision_ms, row.label_available_ms)),
    )?;
    let folds = plan
        .walk_forward
        .iter()
        .enumerate()
        .map(|(index, fold)| {
            evaluate_fold(&rows, fold, config.trial, &coverage)
                .map_err(|error| format!("walk-forward fold {}: {error}", index + 1))
        })
        .collect::<Result<_, _>>()?;
    Ok(Report {
        trial: config.trial,
        score_format: ScoreFormat::DimensionlessBinary64,
        folds,
    })
}

#[allow(clippy::indexing_slicing, clippy::cast_precision_loss)] // Validated splitter indices and bounded row counts.
fn evaluate_fold(
    rows: &[Row],
    fold: &validation::Split,
    trial: Trial,
    coverage: &Range<u64>,
) -> Result<FoldReport, String> {
    let [block] = fold.test.as_slice() else {
        return Err("expected one test block".into());
    };
    let test = &rows[block.rows.clone()];
    let cutoff_ms = rows[block.rows.start].decision_ms;
    let scale = fit_scale(rows, &fold.train, trial, coverage)?;
    let squared_error = test.iter().try_fold(0.0, |sum, row| {
        let logit = feature(row.decision_ms, trial, row.window(trial, coverage)?, scale)
            .map_err(|error| format!("decision {}: {error}", row.decision_ms))?;
        let probability = 1.0 / (1.0 + (-logit).exp());
        Ok::<_, String>(sum + brier(probability, row.up))
    })?;
    Ok(FoldReport {
        cutoff_ms,
        train_rows: fold.train.len(),
        test_rows: test.len(),
        scale_through_ms: scale.through_ms,
        sigma: scale.sigma,
        result: Scores {
            baseline_brier: 0.25,
            challenger_brier: squared_error / test.len() as f64,
        },
    })
}

#[allow(clippy::indexing_slicing, clippy::cast_precision_loss)]
fn fit_scale(
    rows: &[Row],
    train: &[usize],
    trial: Trial,
    coverage: &Range<u64>,
) -> Result<Scale, String> {
    let [_, .., last] = train else {
        return Err("need at least two training windows to fit scale".into());
    };
    let through_ms = rows[*last].decision_ms;
    let mut mean = 0.0;
    let mut sum_squared_deviations = 0.0;
    for (index, &row_index) in train.iter().enumerate() {
        let row = &rows[row_index];
        let value = window_return(row.decision_ms, trial, row.window(trial, coverage)?)
            .map_err(|error| format!("decision {}: {error}", row.decision_ms))?;
        let delta = value - mean;
        mean += delta / (index + 1) as f64;
        sum_squared_deviations += delta * (value - mean);
    }
    let sigma = (sum_squared_deviations / (train.len() - 1) as f64).sqrt();
    if !sigma.is_finite() || sigma <= 0.0 {
        return Err("need a positive finite training scale".into());
    }
    Ok(Scale {
        lookback_ms: trial.lookback_ms(),
        through_ms,
        available_ms: through_ms,
        sigma,
    })
}
