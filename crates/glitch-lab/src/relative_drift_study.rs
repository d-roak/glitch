//! Ledger-backed relative-return diagnostics for a synthetic binary series.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless forecast statistics.

use std::{collections::BTreeMap, ops::Range, path::Path};

use glitch_stats::{
    permutation::PermutationReport,
    relative_drift::{Asset, Panel, TRIALS, Trial},
    validation,
};
use serde::{Deserialize, Serialize};

use crate::{
    Cell, CellInput, DatasetFiles, DatasetRecord, Outcome, StudyError,
    bar_drift_study::{
        Config as SplitConfig, DailyNull, DailyNullConfig, ScoreFormat, Scores, brier, daily_plan,
        plan_fixture, score_null,
    },
    run_new_study,
};

const REPORT_KEY: &str = "synthetic_relative_drift_daily_null_v1";

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub target: Asset,
    pub split: SplitConfig,
    pub seed: u64,
    pub alpha_ppm: u32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CellConfig {
    target: Asset,
    split: SplitConfig,
    trial: Trial,
    daily_null: DailyNull,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    target: Asset,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    decision_ms: u64,
    label_available_ms: u64,
    up: bool,
    bar1: Option<Panel>,
    bar3: Option<Panel>,
    bar6: Option<Panel>,
    bar12: Option<Panel>,
}

impl Row {
    fn probability(&self, config: CellConfig, coverage: &Range<u64>) -> Result<f64, String> {
        let panel = match config.trial {
            Trial::Bars1Positive | Trial::Bars1Negative => self.bar1,
            Trial::Bars3Positive | Trial::Bars3Negative => self.bar3,
            Trial::Bars6Positive | Trial::Bars6Negative => self.bar6,
            Trial::Bars12Positive | Trial::Bars12Negative => self.bar12,
        }
        .filter(|panel| {
            [panel.btc, panel.eth, panel.sol]
                .iter()
                .all(|window| coverage.contains(&window.start_ms))
        })
        .ok_or("missing or out-of-coverage panel")?;
        let feature = panel
            .feature(self.decision_ms, config.target, config.trial)
            .map_err(|error| error.to_string())?;
        Ok(1.0 / (1.0 + (-feature.centered_log_return).exp()))
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub target: Asset,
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
    pub daily_null: PermutationReport,
}

/// Register both signs at each frozen horizon for the declared fixture target.
/// The fixture supplies synthetic labels for that asset and completed panels
/// from one synthetic source. The fixed unit-slope mapping requires no fit.
pub fn run(
    registry_path: &Path,
    declared_at_ms: i64,
    evaluator_sha256: &str,
    dataset: &DatasetRecord,
    files: &DatasetFiles,
    config: Config,
) -> Result<Vec<String>, StudyError> {
    let daily_null = DailyNullConfig {
        split: config.split,
        seed: config.seed,
        alpha_ppm: config.alpha_ppm,
    }
    .into();
    let cells = TRIALS
        .into_iter()
        .map(|trial| {
            let name = serde_json::from_value::<String>(serde_json::to_value(trial)?)?;
            Ok(Cell {
                id: format!("{REPORT_KEY}/{name}"),
                dataset: dataset.clone(),
                config: serde_json::to_value(CellConfig {
                    target: config.target,
                    split: config.split,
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
                metrics: BTreeMap::from([(REPORT_KEY.to_owned(), report)]),
            },
            Err(reason) => Outcome::Untestable { reason },
        },
    )
}

fn evaluate(input: CellInput<'_>) -> Result<Report, String> {
    let config: CellConfig =
        serde_json::from_value(input.cell.config.clone()).map_err(|error| error.to_string())?;
    let fixture: Fixture = serde_json::from_slice(input.data).map_err(|error| error.to_string())?;
    if fixture.target != config.target {
        return Err("fixture label target does not match the declaration".into());
    }
    let coverage = input.cell.dataset.coverage_ms();
    let plan = plan_fixture(
        config.split,
        &coverage,
        fixture
            .rows
            .iter()
            .map(|row| (row.decision_ms, row.label_available_ms)),
    )?;
    let folds = plan
        .walk_forward
        .iter()
        .enumerate()
        .map(|(index, fold)| {
            evaluate_fold(&fixture.rows, fold, config, &coverage, &input.cell.id)
                .map_err(|error| format!("walk-forward fold {}: {error}", index + 1))
        })
        .collect::<Result<_, _>>()?;
    Ok(Report {
        target: config.target,
        trial: config.trial,
        score_format: ScoreFormat::DimensionlessBinary64,
        folds,
    })
}

#[allow(clippy::indexing_slicing, clippy::cast_precision_loss)] // Validated splitter ranges and bounded row counts.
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
    let plan = daily_plan(
        test.iter().map(|row| row.decision_ms),
        cell_id,
        config.daily_null,
    )?;
    let probabilities = test
        .iter()
        .map(|row| {
            row.probability(config, coverage)
                .map_err(|error| format!("decision {}: {error}", row.decision_ms))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let labels: Vec<_> = test.iter().map(|row| row.up).collect();
    let loss = probabilities
        .iter()
        .zip(&labels)
        .map(|(&probability, &up)| brier(probability, up))
        .sum::<f64>();
    Ok(FoldReport {
        cutoff_ms: plan.first_bar_ms,
        train_rows: fold.train.len(),
        test_rows: test.len(),
        result: Scores {
            baseline_brier: 0.25,
            challenger_brier: loss / test.len() as f64,
        },
        daily_null: score_null(&plan, &labels, &probabilities)?,
    })
}
