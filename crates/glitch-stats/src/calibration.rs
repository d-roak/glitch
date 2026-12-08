//! Offline pooled binary temperature scaling on a frozen chronological split.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use serde::{Deserialize, Serialize};

use crate::scoring::{self, Dataset, ScoreError};

const MIN_SLOPE: f64 = 1.0 / 64.0;
const MAX_SLOPE: f64 = 64.0;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Fit outcomes must be settled strictly before this timestamp. Evaluation
    /// forecasts must be available at or after it.
    pub cutoff_ms: i64,
    pub scoring: scoring::Config,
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
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("fit rows must be chronological and settle before the declared evaluation cutoff")]
    Chronology,
    #[error("temperature scaling requires a finite forecast strictly between zero and one")]
    Probability,
    #[error("fit block requires both label classes and at least one forecast other than 0.5")]
    Unidentified,
    #[error(transparent)]
    Scoring(#[from] ScoreError),
}

/// Fit once and score both forecasts on the exact same later rows.
/// The caller supplies verified point-in-time forecasts and settled outcomes.
pub fn evaluate(config: &Config, fit: &Dataset, test: &Dataset) -> Result<Report, Error> {
    let slope = fit_slope(config, fit)?;
    if test
        .rows
        .iter()
        .any(|row| row.forecast_at_ms < config.cutoff_ms)
    {
        return Err(Error::Chronology);
    }

    let mut calibrated = test.clone();
    for row in &mut calibrated.rows {
        let logit = log_odds(row.model)?;
        if slope != 1.0 {
            row.model = sigmoid(slope * logit).clamp(f64::from_bits(1), 1.0 - f64::EPSILON / 2.0);
        }
    }

    Ok(Report {
        cutoff_ms: config.cutoff_ms,
        fit_rows: fit.rows.len(),
        slope,
        intercept: 0.0,
        slope_at_bound: slope == MIN_SLOPE || slope == MAX_SLOPE,
        before: scoring::evaluate(&config.scoring, test)?,
        after: scoring::evaluate(&config.scoring, &calibrated)?,
    })
}

fn fit_slope(config: &Config, fit: &Dataset) -> Result<f64, Error> {
    if fit.label_source != config.scoring.label_source {
        return Err(ScoreError::LabelSource.into());
    }
    let mut previous = i64::MIN;
    let mut points = Vec::with_capacity(fit.rows.len());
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
        points.push((log_odds(row.model)?, row.outcome));
    }
    if !points.iter().any(|&(_, y)| y)
        || !points.iter().any(|&(_, y)| !y)
        || !points.iter().any(|&(x, _)| x != 0.0)
    {
        return Err(Error::Unidentified);
    }

    // The binary negative log likelihood is convex in inverse temperature.
    // For y = 1, use -sigmoid(-z) to avoid cancellation in sigmoid(z) - 1.
    let derivative = |slope: f64| {
        points
            .iter()
            .map(|&(x, y)| {
                let z = slope * x;
                x * if y { -sigmoid(-z) } else { sigmoid(z) }
            })
            .sum::<f64>()
    };
    if derivative(MIN_SLOPE) >= 0.0 {
        return Ok(MIN_SLOPE);
    }
    if derivative(MAX_SLOPE) <= 0.0 {
        return Ok(MAX_SLOPE);
    }
    let (mut low, mut high) = (MIN_SLOPE, MAX_SLOPE);
    for _ in 0..64 {
        let middle = f64::midpoint(low, high);
        if derivative(middle) > 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    let slope = f64::midpoint(low, high);
    // Preserve the original probabilities when the fit recovers the identity
    // within rounding error.
    Ok(if (slope - 1.0).abs() <= 32.0 * f64::EPSILON {
        1.0
    } else {
        slope
    })
}

fn log_odds(p: f64) -> Result<f64, Error> {
    if 0.0 < p && p < 1.0 {
        Ok(p.ln() - (-p).ln_1p())
    } else {
        Err(Error::Probability)
    }
}

fn sigmoid(z: f64) -> f64 {
    let tail = (-z.abs()).exp();
    if z >= 0.0 {
        1.0 / (1.0 + tail)
    } else {
        tail / (1.0 + tail)
    }
}
