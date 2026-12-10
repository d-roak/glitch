//! Shifted Hayashi–Yoshida covariation on dimensionless statistical inputs.
//! Positive lags align later follower observations with earlier leader observations.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub time_ms: i64,
    /// Dimensionless level (for example a log-relative price), never a monetary amount.
    pub level: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LagGrid {
    /// Strictly increasing, declared before evaluation.
    pub lags_ms: Vec<i64>,
}

impl LagGrid {
    /// Reject an empty, duplicated or unordered lag grid.
    /// # Errors
    /// Returns an error if the lag grid is invalid.
    pub fn validate(&self) -> Result<(), EstimateError> {
        if self.lags_ms.is_empty()
            || self
                .lags_ms
                .iter()
                .zip(self.lags_ms.iter().skip(1))
                .any(|(a, b)| a >= b)
        {
            return Err(EstimateError::Grid);
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub grid: LagGrid,
    pub trials: Vec<Trial>,
    /// All exact ties at the nonzero maximum absolute score, in grid order.
    pub best_lags_ms: Vec<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Trial {
    pub lag_ms: i64,
    pub outcome: TrialOutcome,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrialOutcome {
    Measured {
        covariance: f64,
        /// Covariation divided by the geometric mean of full-stream realized
        /// variations. Asynchronous overlaps can give magnitudes above one.
        normalized_score: f64,
        overlap_pairs: usize,
    },
    NoOverlap {},
    ZeroVariation {},
    UnrepresentableStatistic {},
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum EstimateError {
    #[error("lag grid must be nonempty and strictly increasing")]
    Grid,
    #[error(
        "each series needs at least two finite samples in strictly increasing time order with finite increments"
    )]
    Samples,
}

struct Increment {
    start: i128,
    end: i128,
    change: f64,
}

fn increments(samples: &[Sample]) -> Result<Vec<Increment>, EstimateError> {
    if samples.len() < 2 || samples.iter().any(|sample| !sample.level.is_finite()) {
        return Err(EstimateError::Samples);
    }
    samples
        .iter()
        .zip(samples.iter().skip(1))
        .map(|(previous, current)| {
            let change = current.level - previous.level;
            if previous.time_ms >= current.time_ms || !change.is_finite() {
                return Err(EstimateError::Samples);
            }
            Ok(Increment {
                start: i128::from(previous.time_ms),
                end: i128::from(current.time_ms),
                change,
            })
        })
        .collect()
}

fn scan(x: &[Increment], y: &[Increment], lag: i64, norms: (f64, f64)) -> TrialOutcome {
    let (mut i, mut j) = (0, 0);
    let mut covariance = 0.0;
    let mut overlap_pairs = 0;
    let shift = i128::from(lag);
    while let (Some(a), Some(b)) = (x.get(i), y.get(j)) {
        let shifted_end = b.end - shift;
        if a.start.max(b.start - shift) < a.end.min(shifted_end) {
            covariance += a.change * b.change;
            overlap_pairs += 1;
        }
        // An interval can still overlap another interval on the opposite side.
        // Advance only the side ending first, or both when their ends coincide.
        if a.end <= shifted_end {
            i += 1;
        }
        if shifted_end <= a.end {
            j += 1;
        }
    }
    if overlap_pairs == 0 {
        return TrialOutcome::NoOverlap {};
    }
    if norms.0 == 0.0 || norms.1 == 0.0 {
        return TrialOutcome::ZeroVariation {};
    }
    let scale = norms.0 * norms.1;
    let normalized_score = covariance / scale;
    if scale == 0.0
        || !scale.is_finite()
        || !covariance.is_finite()
        || !normalized_score.is_finite()
    {
        return TrialOutcome::UnrepresentableStatistic {};
    }
    TrialOutcome::Measured {
        covariance,
        normalized_score,
        overlap_pairs,
    }
}

/// Evaluate every lag using the overlap contrast of Hoffmann, Rosenbaum and
/// Yoshida (2013), section 3.2, on the full supplied series for both signs.
/// Callers must partition discontinuous recordings before calling this function.
///
/// # Errors
/// Returns an error for an invalid grid or malformed series.
pub fn estimate(
    grid: &LagGrid,
    leader: &[Sample],
    follower: &[Sample],
) -> Result<Report, EstimateError> {
    grid.validate()?;
    let x = increments(leader)?;
    let y = increments(follower)?;
    let norm = |series: &[Increment]| {
        series
            .iter()
            .fold(0.0_f64, |norm, interval| norm.hypot(interval.change))
    };
    let norms = (norm(&x), norm(&y));

    let mut best = 0.0;
    let mut best_lags_ms = Vec::new();
    let mut trials = Vec::with_capacity(grid.lags_ms.len());
    for &lag_ms in &grid.lags_ms {
        let outcome = scan(&x, &y, lag_ms, norms);
        if let TrialOutcome::Measured {
            normalized_score, ..
        } = outcome
        {
            let score = normalized_score.abs();
            match score.total_cmp(&best) {
                Ordering::Greater => {
                    best = score;
                    best_lags_ms.clear();
                    best_lags_ms.push(lag_ms);
                }
                Ordering::Equal if score > 0.0 => best_lags_ms.push(lag_ms),
                _ => {}
            }
        }
        trials.push(Trial { lag_ms, outcome });
    }
    Ok(Report {
        grid: grid.clone(),
        trials,
        best_lags_ms,
    })
}
