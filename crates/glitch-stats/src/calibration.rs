//! Offline pooled binary calibration on a frozen chronological split.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

mod coefficients;
mod expiry;
mod paired;
mod study;
pub use coefficients::PlattCoefficientUncertainty;
pub use expiry::{
    Expiry, ExpiryBucket, ExpiryConfig, ExpiryReport, PlattCoefficients, evaluate_expiry_platt,
};
pub use paired::{Interval, PairedLoss, PairedReport};
pub use study::{
    Fold, Ledger, Study, StudyError, Trial, Variant, evaluate_study, evaluate_study_with_expiries,
};

use crate::scoring::{self, Dataset, IsotonicBlock, ScoreError};

const MIN_SLOPE: f64 = 1.0 / 64.0;
const MAX_SLOPE: f64 = 64.0;
const MAX_INTERCEPT: f64 = 64.0;
const MIN_ISOTONIC_STEP_ROWS: usize = 200;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Fit outcomes must be settled strictly before this timestamp. Evaluation
    /// forecasts must be available at or after it.
    pub cutoff_ms: i64,
    pub scoring: scoring::Config,
    /// Enable paired intervals using this many UTC-day lags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_hac_lags: Option<NonZeroUsize>,
    /// Enable pointwise reliability intervals using this many UTC-day lags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reliability_hac_lags: Option<NonZeroUsize>,
    /// Enable pooled Platt coefficient intervals using this many UTC-day lags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platt_coefficient_hac_lags: Option<NonZeroUsize>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub cutoff_ms: i64,
    pub fit_rows: usize,
    /// Inverse temperature, represented in IEEE-754 binary64.
    pub slope: f64,
    /// Fixed at zero, represented in IEEE-754 binary64.
    pub intercept: f64,
    pub slope_at_bound: bool,
    pub before: scoring::Report,
    pub after: scoring::Report,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<PairedReport>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlattReport {
    pub cutoff_ms: i64,
    pub fit_rows: usize,
    /// Log-odds coefficient, represented in IEEE-754 binary64.
    pub slope: f64,
    /// Log-odds offset, represented in IEEE-754 binary64.
    pub intercept: f64,
    pub slope_at_bound: bool,
    pub intercept_at_bound: bool,
    pub before: scoring::Report,
    pub after: scoring::Report,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<PairedReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coefficient_uncertainty: Option<PlattCoefficientUncertainty>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BetaReport {
    pub cutoff_ms: i64,
    pub fit_rows: usize,
    /// Coefficient of ln(p), represented in IEEE-754 binary64.
    pub a: f64,
    /// Coefficient of -ln(1 - p), represented in IEEE-754 binary64.
    pub b: f64,
    /// Log-odds offset, represented in IEEE-754 binary64.
    pub intercept: f64,
    pub a_at_bound: bool,
    pub b_at_bound: bool,
    pub intercept_at_bound: bool,
    pub before: scoring::Report,
    pub after: scoring::Report,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<PairedReport>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OnlineConfig {
    pub split: Config,
    /// Normalized gradient step in (0, 1].
    pub learning_rate: f64,
    /// Fraction of the previous deviation from identity retained per update.
    pub retention: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OnlineReport {
    pub cutoff_ms: i64,
    pub fit_rows: usize,
    pub updates: usize,
    pub learning_rate: f64,
    pub retention: f64,
    pub slope: f64,
    pub intercept: f64,
    pub slope_at_bound: bool,
    pub intercept_at_bound: bool,
    pub before: scoring::Report,
    pub after: scoring::Report,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<PairedReport>,
}

/// A single, predeclared isotonic trial.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IsotonicConfig {
    pub split: Config,
    pub min_rows_per_step: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IsotonicReport {
    pub cutoff_ms: i64,
    pub fit_rows: usize,
    pub min_rows_per_step: usize,
    /// Fitted support and empirical rates before clipping to open probabilities.
    pub steps: Vec<IsotonicBlock>,
    pub before: scoring::Report,
    pub after: scoring::Report,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<PairedReport>,
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("fit rows must be chronological and settle before the declared evaluation cutoff")]
    Chronology,
    #[error("calibration requires a finite forecast strictly between zero and one")]
    Probability,
    #[error("fit block requires both label classes and at least one forecast other than 0.5")]
    Unidentified,
    #[error("Platt fit requires both label classes and at least two distinct logits")]
    UnidentifiedPlatt,
    #[error("beta fit requires both label classes and at least three distinct forecasts")]
    UnidentifiedBeta,
    #[error("online learning rate must be in (0, 1] and retention in [0, 1)")]
    OnlineParameters,
    #[error("online calibration requires at least one settled fit row")]
    EmptyOnlineFit,
    #[error("isotonic minimum must be at least {MIN_ISOTONIC_STEP_ROWS} rows per step")]
    IsotonicMinimum,
    #[error("isotonic step has {rows} rows, below the declared minimum of {minimum}")]
    IsotonicStepTooSmall { rows: usize, minimum: usize },
    #[error("expiry boundaries must be nonempty, positive and strictly increasing")]
    ExpiryBounds,
    #[error("each row needs a scheduled expiry after its forecast, known by forecast time")]
    ExpiryMetadata,
    #[error(transparent)]
    Scoring(#[from] ScoreError),
}

/// Replay earlier outcomes by settlement batch, then freeze the logistic map
/// before scoring any evaluation rows.
pub fn evaluate_online(
    config: &OnlineConfig,
    fit: &Dataset,
    test: &Dataset,
) -> Result<OnlineReport, Error> {
    if !(0.0 < config.learning_rate
        && config.learning_rate <= 1.0
        && (0.0..1.0).contains(&config.retention))
    {
        return Err(Error::OnlineParameters);
    }
    validate_fit(&config.split, fit)?;
    if fit.rows.is_empty() {
        return Err(Error::EmptyOnlineFit);
    }

    let mut rows: Vec<_> = fit.rows.iter().collect();
    rows.sort_unstable_by(|left, right| {
        left.settles_at_ms
            .cmp(&right.settles_at_ms)
            .then_with(|| left.model.total_cmp(&right.model))
            .then_with(|| left.outcome.cmp(&right.outcome))
    });
    let mut slope = 1.0;
    let mut intercept = 0.0;
    let mut updates = 0;
    for batch in rows.chunk_by(|left, right| left.settles_at_ms == right.settles_at_ms) {
        slope = 1.0 + config.retention * (slope - 1.0);
        intercept *= config.retention;
        let mut slope_gradient = 0.0;
        let mut intercept_gradient = 0.0;
        let mut max_squared_norm: f64 = 1.0;
        for row in batch {
            let x = log_odds(row.model);
            let residual = logistic_residual(slope * x + intercept, row.outcome);
            slope_gradient += x * residual;
            intercept_gradient += residual;
            max_squared_norm = max_squared_norm.max(1.0 + x * x);
        }
        let step = config.learning_rate / (batch.len() as f64 * max_squared_norm);
        slope = (slope - step * slope_gradient).clamp(0.0, MAX_SLOPE);
        intercept = (intercept - step * intercept_gradient).clamp(-MAX_INTERCEPT, MAX_INTERCEPT);
        updates += 1;
    }
    if (slope - 1.0).abs() <= 1e-12 && intercept.abs() <= 1e-12 {
        (slope, intercept) = (1.0, 0.0);
    }
    let (before, after, paired) = score_pair(&config.split, test, |p| {
        validate_probability(p)?;
        Ok(if (slope, intercept) == (1.0, 0.0) {
            p
        } else {
            open_probability(sigmoid(slope * log_odds(p) + intercept))
        })
    })?;
    Ok(OnlineReport {
        cutoff_ms: config.split.cutoff_ms,
        fit_rows: fit.rows.len(),
        updates,
        learning_rate: config.learning_rate,
        retention: config.retention,
        slope,
        intercept,
        slope_at_bound: slope == 0.0 || slope == MAX_SLOPE,
        intercept_at_bound: intercept.abs() == MAX_INTERCEPT,
        before,
        after,
        paired,
    })
}

/// Fit once and score both forecasts on the exact same later rows.
/// The caller supplies verified point-in-time forecasts and settled outcomes.
pub fn evaluate(config: &Config, fit: &Dataset, test: &Dataset) -> Result<Report, Error> {
    let slope = fit_slope(config, fit)?;
    let (before, after, paired) = score_pair(config, test, |p| {
        validate_probability(p)?;
        let logit = log_odds(p);
        Ok(if slope == 1.0 {
            p
        } else {
            open_probability(sigmoid(slope * logit))
        })
    })?;

    Ok(Report {
        cutoff_ms: config.cutoff_ms,
        fit_rows: fit.rows.len(),
        slope,
        intercept: 0.0,
        slope_at_bound: slope == MIN_SLOPE || slope == MAX_SLOPE,
        before,
        after,
        paired,
    })
}

/// Fit a monotone affine logit map on the earlier block and score the fixed
/// map on the later block.
pub fn evaluate_platt(
    config: &Config,
    fit: &Dataset,
    test: &Dataset,
) -> Result<PlattReport, Error> {
    validate_fit(config, fit)?;
    let (slope, intercept) = fit_platt(fit)?;
    let (before, after, paired) = score_pair(config, test, |p| apply_platt(p, slope, intercept))?;
    let slope_at_bound = slope == 0.0 || slope == MAX_SLOPE;
    let intercept_at_bound = intercept.abs() == MAX_INTERCEPT;
    let coefficient_uncertainty = config.platt_coefficient_hac_lags.map(|lags| {
        coefficients::estimate(
            lags,
            fit,
            slope,
            intercept,
            slope_at_bound || intercept_at_bound,
        )
    });
    Ok(PlattReport {
        cutoff_ms: config.cutoff_ms,
        fit_rows: fit.rows.len(),
        slope,
        intercept,
        slope_at_bound,
        intercept_at_bound,
        before,
        after,
        paired,
        coefficient_uncertainty,
    })
}

fn fit_platt(fit: &Dataset) -> Result<(f64, f64), Error> {
    let points: Vec<_> = fit
        .rows
        .iter()
        .map(|row| (log_odds(row.model), row.outcome))
        .collect();
    let Some(&(first, _)) = points.first() else {
        return Err(Error::UnidentifiedPlatt);
    };
    if !points.iter().any(|&(_, y)| y)
        || !points.iter().any(|&(_, y)| !y)
        || !points.iter().any(|&(x, _)| x != first)
    {
        return Err(Error::UnidentifiedPlatt);
    }

    let intercept_for = |slope| {
        minimize_convex(-MAX_INTERCEPT, MAX_INTERCEPT, |intercept| {
            points
                .iter()
                .map(|&(x, y)| logistic_residual(slope * x + intercept, y))
                .sum()
        })
    };
    // Profiling out the intercept preserves convexity. At its constrained
    // optimum the derivative of the profile is the partial slope derivative.
    let slope = minimize_convex(0.0, MAX_SLOPE, |slope| {
        let intercept = intercept_for(slope);
        points
            .iter()
            .map(|&(x, y)| x * logistic_residual(slope * x + intercept, y))
            .sum()
    });
    let intercept = intercept_for(slope);
    Ok(
        if (slope - 1.0).abs() <= 1e-12 && intercept.abs() <= 1e-12 {
            (1.0, 0.0)
        } else {
            (slope, intercept)
        },
    )
}

fn apply_platt(p: f64, slope: f64, intercept: f64) -> Result<f64, Error> {
    validate_probability(p)?;
    Ok(if slope == 1.0 && intercept == 0.0 {
        p
    } else {
        open_probability(sigmoid(slope * log_odds(p) + intercept))
    })
}

/// Fit a monotone beta map on earlier settled rows and score the fixed
/// map on the exact same later rows as the uncalibrated forecasts.
pub fn evaluate_beta(config: &Config, fit: &Dataset, test: &Dataset) -> Result<BetaReport, Error> {
    validate_fit(config, fit)?;
    let (a, b, intercept) = fit_beta(fit)?;
    let (before, after, paired) = score_pair(config, test, |p| {
        validate_probability(p)?;
        Ok(if (a, b, intercept) == (1.0, 1.0, 0.0) {
            p
        } else {
            open_probability(sigmoid(a * p.ln() - b * (-p).ln_1p() + intercept))
        })
    })?;
    Ok(BetaReport {
        cutoff_ms: config.cutoff_ms,
        fit_rows: fit.rows.len(),
        a,
        b,
        intercept,
        a_at_bound: a == 0.0 || a == MAX_SLOPE,
        b_at_bound: b == 0.0 || b == MAX_SLOPE,
        intercept_at_bound: intercept.abs() == MAX_INTERCEPT,
        before,
        after,
        paired,
    })
}

struct BetaPoint {
    log_p: f64,
    negative_log_complement: f64,
    positives: f64,
    negatives: f64,
}

impl BetaPoint {
    fn residual(&self, a: f64, b: f64, intercept: f64) -> f64 {
        let logit = a * self.log_p + b * self.negative_log_complement + intercept;
        self.negatives * sigmoid(logit) - self.positives * sigmoid(-logit)
    }
}

fn fit_beta(fit: &Dataset) -> Result<(f64, f64, f64), Error> {
    if !fit.rows.iter().any(|row| row.outcome) || !fit.rows.iter().any(|row| !row.outcome) {
        return Err(Error::UnidentifiedBeta);
    }

    // Group repeated probabilities without changing the likelihood.
    let mut rows: Vec<_> = fit.rows.iter().collect();
    rows.sort_unstable_by(|left, right| left.model.total_cmp(&right.model));
    let points: Vec<_> = rows
        .chunk_by(|left, right| left.model == right.model)
        .filter_map(|group| {
            let p = group.first()?.model;
            let positives = group.iter().filter(|row| row.outcome).count();
            Some(BetaPoint {
                log_p: p.ln(),
                negative_log_complement: -(-p).ln_1p(),
                positives: positives as f64,
                negatives: (group.len() - positives) as f64,
            })
        })
        .collect();
    if points.len() < 3 {
        return Err(Error::UnidentifiedBeta);
    }

    // Each profiled loss remains convex. Its derivative is the partial
    // derivative at the bounded optimum of the coefficients profiled out.
    let intercept_for = |a, b| {
        minimize_convex(-MAX_INTERCEPT, MAX_INTERCEPT, |intercept| {
            points
                .iter()
                .map(|point| point.residual(a, b, intercept))
                .sum()
        })
    };
    let b_for = |a| {
        minimize_convex(0.0, MAX_SLOPE, |b| {
            let intercept = intercept_for(a, b);
            points
                .iter()
                .map(|point| point.negative_log_complement * point.residual(a, b, intercept))
                .sum()
        })
    };
    let a = minimize_convex(0.0, MAX_SLOPE, |a| {
        let b = b_for(a);
        let intercept = intercept_for(a, b);
        points
            .iter()
            .map(|point| point.log_p * point.residual(a, b, intercept))
            .sum()
    });
    let b = b_for(a);
    let intercept = intercept_for(a, b);
    Ok(
        if (a - 1.0).abs() <= 1e-12 && (b - 1.0).abs() <= 1e-12 && intercept.abs() <= 1e-12 {
            (1.0, 1.0, 0.0)
        } else {
            (a, b, intercept)
        },
    )
}

/// Fit PAV on the earlier rows and reject the entire trial if any step
/// lacks the declared support. Apply the fixed map to the later block.
pub fn evaluate_isotonic(
    config: &IsotonicConfig,
    fit: &Dataset,
    test: &Dataset,
) -> Result<IsotonicReport, Error> {
    let minimum = config.min_rows_per_step;
    if minimum < MIN_ISOTONIC_STEP_ROWS {
        return Err(Error::IsotonicMinimum);
    }
    validate_fit(&config.split, fit)?;
    if fit.rows.len() < minimum {
        return Err(Error::IsotonicStepTooSmall {
            rows: fit.rows.len(),
            minimum,
        });
    }

    let steps = scoring::isotonic(&fit.rows);
    if let Some(step) = steps.iter().find(|step| step.count < minimum) {
        return Err(Error::IsotonicStepTooSmall {
            rows: step.count,
            minimum,
        });
    }
    let (before, after, paired) = score_pair(&config.split, test, |p| {
        validate_probability(p)?;
        // Change steps at the next observed lower bound and extend the outer
        // steps beyond the observed support.
        let index = steps.partition_point(|step| step.low_probability <= p);
        let step = steps
            .get(index.saturating_sub(1))
            .ok_or(Error::Unidentified)?;
        Ok(open_probability(step.observed_rate))
    })?;

    Ok(IsotonicReport {
        cutoff_ms: config.split.cutoff_ms,
        fit_rows: fit.rows.len(),
        min_rows_per_step: minimum,
        steps,
        before,
        after,
        paired,
    })
}

fn score_pair(
    config: &Config,
    test: &Dataset,
    predict: impl Fn(f64) -> Result<f64, Error>,
) -> Result<(scoring::Report, scoring::Report, Option<PairedReport>), Error> {
    score_pair_by_row(config, test, |_, probability| predict(probability))
}

fn score_pair_by_row(
    config: &Config,
    test: &Dataset,
    predict: impl Fn(usize, f64) -> Result<f64, Error>,
) -> Result<(scoring::Report, scoring::Report, Option<PairedReport>), Error> {
    if test
        .rows
        .iter()
        .any(|row| row.forecast_at_ms < config.cutoff_ms)
    {
        return Err(Error::Chronology);
    }
    let mut calibrated = test.clone();
    for (index, row) in calibrated.rows.iter_mut().enumerate() {
        row.model = predict(index, row.model)?;
    }
    Ok((
        scoring::evaluate_with_reliability(&config.scoring, test, config.reliability_hac_lags)?,
        scoring::evaluate_with_reliability(
            &config.scoring,
            &calibrated,
            config.reliability_hac_lags,
        )?,
        config
            .paired_hac_lags
            .map(|lags| paired::compare(lags, test, &calibrated)),
    ))
}

fn validate_fit(config: &Config, fit: &Dataset) -> Result<(), Error> {
    if fit.label_source != config.scoring.label_source {
        return Err(ScoreError::LabelSource.into());
    }
    let mut previous = i64::MIN;
    for row in &fit.rows {
        if row.label_source != fit.label_source {
            return Err(ScoreError::LabelSource.into());
        }
        if row.forecast_at_ms < previous
            || row.forecast_at_ms >= row.settles_at_ms
            || row.settles_at_ms >= config.cutoff_ms
        {
            return Err(Error::Chronology);
        }
        previous = row.forecast_at_ms;
        validate_probability(row.model)?;
    }
    Ok(())
}

fn fit_slope(config: &Config, fit: &Dataset) -> Result<f64, Error> {
    validate_fit(config, fit)?;
    let points: Vec<_> = fit
        .rows
        .iter()
        .map(|row| (log_odds(row.model), row.outcome))
        .collect();
    if !points.iter().any(|&(_, y)| y)
        || !points.iter().any(|&(_, y)| !y)
        || !points.iter().any(|&(x, _)| x != 0.0)
    {
        return Err(Error::Unidentified);
    }

    // The binary negative log likelihood is convex in inverse temperature.
    // For y = 1, use -sigmoid(-z) to avoid cancellation in sigmoid(z) - 1.
    let slope = minimize_convex(MIN_SLOPE, MAX_SLOPE, |slope| {
        points
            .iter()
            .map(|&(x, y)| x * logistic_residual(slope * x, y))
            .sum()
    });
    // Preserve the original probabilities when the fit recovers the identity
    // within rounding error.
    Ok(if (slope - 1.0).abs() <= 32.0 * f64::EPSILON {
        1.0
    } else {
        slope
    })
}

/// Find the bounded minimum of a differentiable convex objective.
fn minimize_convex(mut low: f64, mut high: f64, derivative: impl Fn(f64) -> f64) -> f64 {
    if derivative(low) >= 0.0 {
        return low;
    }
    if derivative(high) <= 0.0 {
        return high;
    }
    for _ in 0..64 {
        let middle = f64::midpoint(low, high);
        if middle == low || middle == high {
            break;
        }
        if derivative(middle) > 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    f64::midpoint(low, high)
}

pub(crate) fn logistic_residual(logit: f64, outcome: bool) -> f64 {
    // Use the negative tail for positive labels to avoid subtracting from 1.
    if outcome {
        -sigmoid(-logit)
    } else {
        sigmoid(logit)
    }
}

fn validate_probability(p: f64) -> Result<(), Error> {
    if 0.0 < p && p < 1.0 {
        Ok(())
    } else {
        Err(Error::Probability)
    }
}

fn log_odds(p: f64) -> f64 {
    p.ln() - (-p).ln_1p()
}

fn open_probability(p: f64) -> f64 {
    p.clamp(f64::from_bits(1), 1.0 - f64::EPSILON / 2.0)
}

fn sigmoid(z: f64) -> f64 {
    let tail = (-z.abs()).exp();
    if z >= 0.0 {
        1.0 / (1.0 + tail)
    } else {
        tail / (1.0 + tail)
    }
}
