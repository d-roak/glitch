//! Ledger-backed walk-forward diagnostic for synthetic binary labels.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless forecast statistics.

use std::{collections::BTreeMap, ops::Range, path::Path};

use glitch_stats::{
    bar_drift::{BarFeatures, Model, Sample, TRIALS, Trial},
    validation::{self, Interval},
};
use serde::{Deserialize, Serialize};

use crate::{Cell, CellInput, DatasetFiles, DatasetRecord, Outcome, StudyError, run_new_study};

const BAR_MS: u64 = 300_000;
const REPORT_KEY: &str = "synthetic_bar_drift_v1";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub groups: usize,
    pub initial_train_groups: usize,
    pub embargo_ms: u64,
}

impl Config {
    fn validation_config(self) -> validation::Config {
        validation::Config {
            groups: self.groups,
            initial_train_groups: self.initial_train_groups,
            test_groups: 1,
            embargo_ms: self.embargo_ms,
            max_label_horizon_ms: BAR_MS,
        }
    }
}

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
    bar1: Option<BarFeatures>,
    bar3: Option<BarFeatures>,
    bar6: Option<BarFeatures>,
    bar12: Option<BarFeatures>,
}

impl Row {
    fn sample(&self, trial: Trial, coverage: &Range<u64>) -> Result<Sample, String> {
        let features = match trial {
            Trial::Bar1Positive | Trial::Bar1Negative => self.bar1,
            Trial::Bar3Positive | Trial::Bar3Negative => self.bar3,
            Trial::Bar6Positive | Trial::Bar6Negative => self.bar6,
            Trial::Bar12Positive | Trial::Bar12Negative => self.bar12,
        }
        .filter(|features| coverage.contains(&features.window.start_ms))
        .ok_or_else(|| format!("missing or out-of-coverage feature at {}", self.decision_ms))?;
        Ok(Sample {
            decision_ms: self.decision_ms,
            features,
            baseline_logit: 0.0,
            outcome: self.up,
            label_available_ms: self.label_available_ms,
        })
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
    pub result: Scores,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreFormat {
    DimensionlessBinary64,
}

/// Both Brier scores are dimensionless IEEE-754 binary64 statistics.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scores {
    pub baseline_brier: f64,
    pub challenger_brier: f64,
}

/// Freeze the eight existing signed variants, then evaluate their verified
/// local fixture bytes against a fixed half-probability baseline. Each fixture
/// represents one synthetic series of five-minute decisions. No market or
/// settlement inference is made from the fixture labels.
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
            Ok(Cell {
                id: format!(
                    "{REPORT_KEY}/{}",
                    serde_json::from_value::<String>(serde_json::to_value(trial)?)?
                ),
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
    if rows
        .windows(2)
        .any(|pair| matches!(pair, [a, b] if a.decision_ms >= b.decision_ms))
    {
        return Err("fixture decisions must be strictly increasing".into());
    }
    let labels = rows
        .iter()
        .map(|row| {
            if !coverage.contains(&row.decision_ms)
                || !coverage.contains(&row.label_available_ms)
                || row.decision_ms >= row.label_available_ms
                || !row.decision_ms.is_multiple_of(BAR_MS)
            {
                return Err(format!("invalid fixture timestamps at {}", row.decision_ms));
            }
            Ok(Interval {
                start_ms: row.decision_ms,
                end_ms: row.label_available_ms,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let plan = validation::plan(config.split.validation_config(), &labels)
        .map_err(|error| error.to_string())?;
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

#[allow(clippy::indexing_slicing)] // The validated splitter returns ranges in the input rows.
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
    let training = fold
        .train
        .iter()
        .map(|&index| rows[index].sample(trial, coverage))
        .collect::<Result<Vec<_>, _>>()?;
    let model = Model::fit(trial, cutoff_ms, &training).map_err(|error| error.to_string())?;
    let mut squared_error = 0.0;
    for row in test {
        let sample = row.sample(trial, coverage)?;
        let logit = model
            .logit(sample.decision_ms, sample.features, sample.baseline_logit)
            .map_err(|error| error.to_string())?;
        let probability = 1.0 / (1.0 + (-logit).exp());
        squared_error += (probability - f64::from(u8::from(row.up))).powi(2);
    }
    #[allow(clippy::cast_precision_loss)] // The splitter bounds row visits.
    let challenger_brier = squared_error / test.len() as f64;
    Ok(FoldReport {
        cutoff_ms,
        train_rows: training.len(),
        test_rows: test.len(),
        result: Scores {
            baseline_brier: 0.25,
            challenger_brier,
        },
    })
}
