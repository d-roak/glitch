//! Ledger-backed walk-forward diagnostic for synthetic binary labels.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless forecast statistics.

use std::{collections::BTreeMap, ops::Range, path::Path};

use glitch_stats::{
    bar_drift::{BarFeatures, Model, Sample, TRIALS, Trial},
    permutation::{BlockMode, Matching, PermutationPlan, PermutationReport, blocked_permutation},
    validation::{self, Interval},
};
use serde::{Deserialize, Serialize};

use crate::{Cell, CellInput, DatasetFiles, DatasetRecord, Outcome, StudyError, run_new_study};

const BAR_MS: u64 = 300_000;
const DAY_MS: u64 = 86_400_000;
const ROWS_PER_DAY: usize = 288;
const NULL_DRAWS: u32 = 1_000;
const GAIN_SCALE: f64 = 1_000_000_000.0;
const DAILY_REPORT_KEY: &str = "synthetic_bar_drift_daily_null_v1";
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

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DailyNullConfig {
    pub split: Config,
    pub seed: u64,
    pub alpha_ppm: u32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DailyNull {
    seed: u64,
    alpha_ppm: u32,
    draws: u32,
}

impl From<DailyNullConfig> for DailyNull {
    fn from(config: DailyNullConfig) -> Self {
        Self {
            seed: config.seed,
            alpha_ppm: config.alpha_ppm,
            draws: NULL_DRAWS,
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CellConfig {
    split: Config,
    trial: Trial,
    #[serde(skip_serializing_if = "Option::is_none")]
    daily_null: Option<DailyNull>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_null: Option<PermutationReport>,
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
    run_study(
        registry_path,
        declared_at_ms,
        evaluator_sha256,
        dataset,
        files,
        config,
        None,
    )
}

/// Freeze the same signed grid with an additional within-fold, whole-UTC-day null.
pub fn run_daily_null(
    registry_path: &Path,
    declared_at_ms: i64,
    evaluator_sha256: &str,
    dataset: &DatasetRecord,
    files: &DatasetFiles,
    config: DailyNullConfig,
) -> Result<Vec<String>, StudyError> {
    run_study(
        registry_path,
        declared_at_ms,
        evaluator_sha256,
        dataset,
        files,
        config.split,
        Some(config.into()),
    )
}

fn run_study(
    registry_path: &Path,
    declared_at_ms: i64,
    evaluator_sha256: &str,
    dataset: &DatasetRecord,
    files: &DatasetFiles,
    config: Config,
    daily_null: Option<DailyNull>,
) -> Result<Vec<String>, StudyError> {
    let report_key = if daily_null.is_some() {
        DAILY_REPORT_KEY
    } else {
        REPORT_KEY
    };
    let cells = TRIALS
        .into_iter()
        .map(|trial| {
            Ok(Cell {
                id: format!(
                    "{report_key}/{}",
                    serde_json::from_value::<String>(serde_json::to_value(trial)?)?
                ),
                dataset: dataset.clone(),
                config: serde_json::to_value(CellConfig {
                    split: config,
                    trial,
                    daily_null,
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
                metrics: BTreeMap::from([(report_key.to_owned(), report)]),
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
            evaluate_fold(&rows, fold, config, &coverage, &input.cell.id)
                .map_err(|error| format!("walk-forward fold {}: {error}", index + 1))
        })
        .collect::<Result<_, _>>()?;
    Ok(Report {
        trial: config.trial,
        score_format: ScoreFormat::DimensionlessBinary64,
        folds,
    })
}

pub(crate) fn plan_fixture(
    config: Config,
    coverage: &Range<u64>,
    timestamps: impl Iterator<Item = (u64, u64)>,
) -> Result<validation::Plan, String> {
    let labels: Vec<_> = timestamps
        .map(|(start_ms, end_ms)| Interval { start_ms, end_ms })
        .collect();
    if labels
        .windows(2)
        .any(|pair| matches!(pair, [a, b] if a.start_ms >= b.start_ms))
    {
        return Err("fixture decisions must be strictly increasing".into());
    }
    for &Interval { start_ms, end_ms } in &labels {
        if !coverage.contains(&start_ms)
            || !coverage.contains(&end_ms)
            || start_ms >= end_ms
            || !start_ms.is_multiple_of(BAR_MS)
        {
            return Err(format!("invalid fixture timestamps at {start_ms}"));
        }
    }
    validation::plan(config.validation_config(), &labels).map_err(|error| error.to_string())
}

#[allow(clippy::indexing_slicing)] // The validated splitter returns ranges in the input rows.
fn evaluate_fold(
    rows: &[Row],
    fold: &validation::Split,
    config: CellConfig,
    coverage: &Range<u64>,
    cell_id: &str,
) -> Result<FoldReport, String> {
    let [block] = fold.test.as_slice() else {
        return Err("expected one test block".into());
    };
    let test = &rows[block.rows.clone()];
    let cutoff_ms = rows[block.rows.start].decision_ms;
    let null_plan = config
        .daily_null
        .map(|settings| daily_plan(test.iter().map(|row| row.decision_ms), cell_id, settings))
        .transpose()?;
    let trial = config.trial;
    let training = fold
        .train
        .iter()
        .map(|&index| rows[index].sample(trial, coverage))
        .collect::<Result<Vec<_>, _>>()?;
    let model = Model::fit(trial, cutoff_ms, &training).map_err(|error| error.to_string())?;
    let mut squared_error = 0.0;
    let mut probabilities = Vec::new();
    for row in test {
        let sample = row.sample(trial, coverage)?;
        let logit = model
            .logit(sample.decision_ms, sample.features, sample.baseline_logit)
            .map_err(|error| error.to_string())?;
        let probability = 1.0 / (1.0 + (-logit).exp());
        squared_error += brier(probability, row.up);
        if null_plan.is_some() {
            probabilities.push(probability);
        }
    }
    #[allow(clippy::cast_precision_loss)] // The splitter bounds row visits.
    let challenger_brier = squared_error / test.len() as f64;
    Ok(FoldReport {
        cutoff_ms,
        daily_null: null_plan
            .map(|plan| {
                score_null(
                    &plan,
                    &test.iter().map(|row| row.up).collect::<Vec<_>>(),
                    &probabilities,
                )
            })
            .transpose()?,
        train_rows: training.len(),
        test_rows: test.len(),
        result: Scores {
            baseline_brier: 0.25,
            challenger_brier,
        },
    })
}

pub(crate) fn daily_plan(
    mut decisions: impl ExactSizeIterator<Item = u64>,
    trial_id: &str,
    settings: DailyNull,
) -> Result<PermutationPlan, String> {
    let count = decisions.len();
    let error = || {
        "daily null requires at least two complete aligned UTC days of contiguous test decisions"
            .to_owned()
    };
    let first_bar_ms = decisions.next().ok_or_else(error)?;
    if !first_bar_ms.is_multiple_of(DAY_MS)
        || count / ROWS_PER_DAY < 2
        || !count.is_multiple_of(ROWS_PER_DAY)
        || decisions
            .try_fold(first_bar_ms, |previous, next| {
                (next.checked_sub(previous) == Some(BAR_MS)).then_some(next)
            })
            .is_none()
    {
        return Err(error());
    }
    Ok(PermutationPlan {
        trial_id: trial_id.to_owned(),
        score_unit: "mean_brier_gain_billionths".into(),
        seed: settings.seed,
        draws: settings.draws,
        alpha_ppm: settings.alpha_ppm,
        first_bar_ms,
        bar_ms: BAR_MS,
        rows_per_block: ROWS_PER_DAY,
        label_horizon_ms: BAR_MS,
        mode: BlockMode::WholeUtcDays,
        matching: Matching::Unrestricted {},
    })
}

pub(crate) fn brier(probability: f64, up: bool) -> f64 {
    (probability - f64::from(u8::from(up))).powi(2)
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub(crate) fn score_null(
    plan: &PermutationPlan,
    labels: &[bool],
    probabilities: &[f64],
) -> Result<PermutationReport, String> {
    blocked_permutation(plan, labels.len(), |order| {
        let loss = probabilities
            .iter()
            .zip(order)
            .try_fold(0.0, |loss, (&probability, &source)| {
                Some(loss + brier(probability, *labels.get(source)?))
            })?;
        let gain = 0.25 - loss / labels.len() as f64;
        // A Brier gain is bounded by [-0.75, 0.25]. Round in the declared
        // statistical units before conversion so the integer rank keeps ties.
        Some((gain * GAIN_SCALE).round() as i64)
    })
    .map_err(|error| error.to_string())
}
