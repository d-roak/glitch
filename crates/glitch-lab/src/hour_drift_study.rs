//! Ledger-backed UTC-hour drift scores for a single synthetic return series.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless forecast statistics.

use std::{collections::BTreeMap, ops::Range, path::Path};

use glitch_stats::{
    hour_drift::{HourFit, HourReturn, TRIALS, Trial},
    validation::{self, Interval},
};
use serde::{Deserialize, Serialize};

pub use crate::bar_drift_study::Config;
use crate::{
    Cell, CellInput, DatasetFiles, DatasetRecord, Outcome, StudyError,
    bar_drift_study::{ScoreFormat, Scores, brier},
    run_new_study,
};

const HOUR_MS: u64 = 3_600_000;
const REPORT_KEY: &str = "synthetic_utc_hour_drift_v1";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CellConfig {
    split: Config,
    trial: Trial,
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
    pub fit_through_ms: u64,
    pub test_rows: usize,
    pub result: Scores,
}

/// Declare both UTC-hour orientations before scoring a verified local fixture.
/// Rows represent completed synthetic UTC hours, and up means a strictly
/// positive log return for that hour.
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
    let rows: Vec<HourReturn> =
        serde_json::from_slice(input.data).map_err(|error| error.to_string())?;
    let intervals = fixture_intervals(&rows, &input.cell.dataset.coverage_ms())?;
    let plan = validation::plan(
        validation::Config {
            groups: config.split.groups,
            initial_train_groups: config.split.initial_train_groups,
            test_groups: 1,
            embargo_ms: config.split.embargo_ms,
            max_label_horizon_ms: HOUR_MS,
        },
        &intervals,
    )
    .map_err(|error| error.to_string())?;
    let folds = plan
        .walk_forward
        .iter()
        .enumerate()
        .map(|(index, fold)| {
            evaluate_fold(&rows, fold, config.trial)
                .map_err(|error| format!("walk-forward fold {}: {error}", index + 1))
        })
        .collect::<Result<_, _>>()?;
    Ok(Report {
        trial: config.trial,
        score_format: ScoreFormat::DimensionlessBinary64,
        folds,
    })
}

fn fixture_intervals(rows: &[HourReturn], coverage: &Range<u64>) -> Result<Vec<Interval>, String> {
    if rows
        .windows(2)
        .any(|pair| matches!(pair, [a, b] if a.start_ms >= b.start_ms))
    {
        return Err("fixture hours must be strictly increasing".into());
    }
    rows.iter()
        .map(|row| {
            if !row.log_return.is_finite()
                || !row.start_ms.is_multiple_of(HOUR_MS)
                || row.start_ms.checked_add(HOUR_MS) != Some(row.available_ms)
                || !coverage.contains(&row.start_ms)
                || !coverage.contains(&row.available_ms)
            {
                return Err(format!("invalid synthetic hour at {}", row.start_ms));
            }
            Ok(Interval {
                start_ms: row.start_ms,
                end_ms: row.available_ms,
            })
        })
        .collect()
}

#[allow(clippy::indexing_slicing, clippy::cast_precision_loss)] // Validated splitter ranges and bounded row counts.
fn evaluate_fold(
    rows: &[HourReturn],
    fold: &validation::Split,
    trial: Trial,
) -> Result<FoldReport, String> {
    let [block] = fold.test.as_slice() else {
        return Err("expected one test block".into());
    };
    let test = &rows[block.rows.clone()];
    let cutoff_ms = rows[block.rows.start].start_ms;
    let training: Vec<_> = fold.train.iter().map(|&index| rows[index]).collect();
    let fit = HourFit::fit(&training, cutoff_ms).map_err(|error| error.to_string())?;
    let fit_through_ms = training
        .last()
        .ok_or("missing training hours")?
        .available_ms;
    let squared_error = test.iter().try_fold(0.0, |loss, row| {
        let logit = fit
            .feature(row.start_ms, trial)
            .map_err(|error| format!("decision {}: {error}", row.start_ms))?;
        let probability = 1.0 / (1.0 + (-logit).exp());
        Ok::<_, String>(loss + brier(probability, row.log_return > 0.0))
    })?;
    Ok(FoldReport {
        cutoff_ms,
        train_rows: training.len(),
        fit_through_ms,
        test_rows: test.len(),
        result: Scores {
            baseline_brier: 0.25,
            challenger_brier: squared_error / test.len() as f64,
        },
    })
}
