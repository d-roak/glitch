//! Evaluate declared calibration alternatives on the purged walk-forward folds.

use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

use super::{
    BetaReport, Config, Error, Expiry, ExpiryConfig, ExpiryReport, IsotonicConfig, IsotonicReport,
    OnlineConfig, OnlineReport, PlattReport, Report, evaluate, evaluate_beta,
    evaluate_expiry_platt, evaluate_isotonic, evaluate_online, evaluate_platt,
};
use crate::{scoring, validation};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Study {
    pub validation: validation::Config,
    pub scoring: scoring::Config,
    /// Apply one predeclared bandwidth to every trial and fold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_hac_lags: Option<NonZeroUsize>,
    /// Enable pointwise reliability intervals using this many UTC-day lags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reliability_hac_lags: Option<NonZeroUsize>,
    /// Enable pooled Platt coefficient intervals using this many UTC-day lags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platt_coefficient_hac_lags: Option<NonZeroUsize>,
    pub variants: Vec<Variant>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum Variant {
    Temperature {},
    Platt {},
    ExpiryPlatt { config: ExpiryConfig },
    Beta {},
    Isotonic { min_rows_per_step: usize },
    Online { learning_rate: f64, retention: f64 },
}

#[derive(Debug, thiserror::Error)]
pub enum StudyError {
    #[error("declare at least one calibration variant")]
    NoVariants,
    #[error("duplicate variant at declaration index {0}")]
    DuplicateVariant(usize),
    #[error("online settings must be finite at declaration index {0}")]
    NonfiniteVariant(usize),
    #[error("row {0} must have nonnegative timestamps and settle after its forecast")]
    Timestamp(usize),
    #[error(transparent)]
    Validation(#[from] validation::Error),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    pub declaration: Study,
    pub folds: Vec<Fold>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fold {
    pub test_group: usize,
    pub cutoff_ms: i64,
    pub fit_rows: usize,
    pub test_rows: usize,
    /// One outcome per declared variant, in declaration order.
    pub trials: Vec<Trial>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Trial {
    Temperature(Report),
    Platt(PlattReport),
    ExpiryPlatt(ExpiryReport),
    Beta(BetaReport),
    Isotonic(IsotonicReport),
    Online(OnlineReport),
    Failed { reason: String },
}

/// Fit on the planner's retained earlier rows and score the entire next block.
/// The input must already contain causally produced out-of-fold forecasts.
pub fn evaluate_study(study: &Study, data: &scoring::Dataset) -> Result<Ledger, StudyError> {
    run(study, data, None)
}

/// Supply forecast-time scheduled expiry metadata in dataset row order.
pub fn evaluate_study_with_expiries(
    study: &Study,
    data: &scoring::Dataset,
    expiries: &[Expiry],
) -> Result<Ledger, StudyError> {
    run(study, data, Some(expiries))
}

#[allow(clippy::indexing_slicing)] // The planner constructs all indices from this dataset.
fn run(
    study: &Study,
    data: &scoring::Dataset,
    expiries: Option<&[Expiry]>,
) -> Result<Ledger, StudyError> {
    let expiries = expiries.filter(|values| values.len() == data.rows.len());
    if study.variants.is_empty() {
        return Err(StudyError::NoVariants);
    }
    for (index, variant) in study.variants.iter().enumerate() {
        if let Variant::Online {
            learning_rate,
            retention,
        } = variant
            && !(learning_rate.is_finite() && retention.is_finite())
        {
            return Err(StudyError::NonfiniteVariant(index));
        }
        if study.variants[..index].contains(variant) {
            return Err(StudyError::DuplicateVariant(index));
        }
    }

    let intervals = data
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if row.forecast_at_ms < 0 || row.settles_at_ms <= row.forecast_at_ms {
                return Err(StudyError::Timestamp(index));
            }
            Ok(validation::Interval {
                start_ms: row.forecast_at_ms.unsigned_abs(),
                end_ms: row.settles_at_ms.unsigned_abs(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let plan = validation::plan(study.validation, &intervals)?;
    let mut folds = Vec::new();
    for split in plan.walk_forward {
        // The walk-forward planner emits exactly one nonempty test block.
        let block = &split.test[0];
        let fit = scoring::Dataset {
            label_source: data.label_source,
            rows: split.train.iter().map(|&i| data.rows[i].clone()).collect(),
        };
        let test = scoring::Dataset {
            label_source: data.label_source,
            rows: data.rows[block.rows.clone()].to_vec(),
        };
        let split_config = Config {
            cutoff_ms: data.rows[block.rows.start].forecast_at_ms,
            scoring: study.scoring.clone(),
            paired_hac_lags: study.paired_hac_lags,
            reliability_hac_lags: study.reliability_hac_lags,
            platt_coefficient_hac_lags: study.platt_coefficient_hac_lags,
        };
        let fit_expiry =
            expiries.map(|values| split.train.iter().map(|&i| values[i]).collect::<Vec<_>>());
        let expiry = fit_expiry
            .as_deref()
            .zip(expiries.map(|values| &values[block.rows.clone()]));
        let trials = study
            .variants
            .iter()
            .map(|variant| {
                evaluate_variant(variant, &split_config, &fit, &test, expiry).unwrap_or_else(
                    |error| Trial::Failed {
                        reason: error.to_string(),
                    },
                )
            })
            .collect();
        folds.push(Fold {
            test_group: block.group,
            cutoff_ms: split_config.cutoff_ms,
            fit_rows: fit.rows.len(),
            test_rows: test.rows.len(),
            trials,
        });
    }
    Ok(Ledger {
        declaration: study.clone(),
        folds,
    })
}

fn evaluate_variant(
    variant: &Variant,
    config: &Config,
    fit: &scoring::Dataset,
    test: &scoring::Dataset,
    expiry: Option<(&[Expiry], &[Expiry])>,
) -> Result<Trial, Error> {
    match *variant {
        Variant::Temperature {} => evaluate(config, fit, test).map(Trial::Temperature),
        Variant::Platt {} => evaluate_platt(config, fit, test).map(Trial::Platt),
        Variant::ExpiryPlatt {
            config: ref declaration,
        } => {
            let (fit_expiry, test_expiry) = expiry.ok_or(Error::ExpiryMetadata)?;
            evaluate_expiry_platt(config, declaration, (fit, fit_expiry), (test, test_expiry))
                .map(Trial::ExpiryPlatt)
        }
        Variant::Beta {} => evaluate_beta(config, fit, test).map(Trial::Beta),
        Variant::Isotonic { min_rows_per_step } => {
            let config = IsotonicConfig {
                split: config.clone(),
                min_rows_per_step,
            };
            evaluate_isotonic(&config, fit, test).map(Trial::Isotonic)
        }
        Variant::Online {
            learning_rate,
            retention,
        } => {
            let config = OnlineConfig {
                split: config.clone(),
                learning_rate,
                retention,
            };
            evaluate_online(&config, fit, test).map(Trial::Online)
        }
    }
}
