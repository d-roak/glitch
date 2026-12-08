//! Offline UTC-hour return shrinkage. Floats represent dimensionless statistics.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use serde::{Deserialize, Serialize};

const HOUR_MS: u64 = 3_600_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trial {
    UtcHourPositive,
    UtcHourNegative,
}

/// Fixed variants for a caller to register before evaluation.
pub const TRIALS: [Trial; 2] = [Trial::UtcHourPositive, Trial::UtcHourNegative];

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HourReturn {
    pub start_ms: u64,
    pub available_ms: u64,
    pub log_return: f64,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum HourError {
    #[error("hourly returns must be finite, aligned, strictly ordered and available by fit cutoff")]
    InvalidReturn,
    #[error("need at least two observed hours and positive residual degrees of freedom")]
    InsufficientData,
    #[error("return moments exceed finite floating-point range")]
    NonFiniteFit,
    #[error("prediction precedes fit cutoff")]
    BeforeFit,
    #[error("no training observations for prediction's UTC hour")]
    UnseenHour,
}

#[derive(Clone, Copy, Default)]
struct Moments {
    count: usize,
    mean: f64,
    squared_deviations: f64,
}

impl Moments {
    fn push(&mut self, value: f64) {
        self.count += 1;
        let delta = value - self.mean;
        self.mean += delta / self.count as f64;
        self.squared_deviations += delta * (value - self.mean);
    }
}

#[derive(Debug)]
pub struct HourFit {
    cutoff_ms: u64,
    means: [Option<f64>; 24],
}

fn utc_hour(timestamp_ms: u64) -> usize {
    (timestamp_ms / HOUR_MS % 24) as usize
}

impl HourFit {
    /// Fit a single source and asset with training rows in increasing start order.
    /// Each row covers exactly one UTC hour. Availability includes any feed delay.
    pub fn fit(rows: &[HourReturn], cutoff_ms: u64) -> Result<Self, HourError> {
        let mut buckets = [Moments::default(); 24];
        let mut previous = None;
        for row in rows {
            if !row.log_return.is_finite()
                || !row.start_ms.is_multiple_of(HOUR_MS)
                || previous.is_some_and(|start| start >= row.start_ms)
                || row
                    .start_ms
                    .checked_add(HOUR_MS)
                    .is_none_or(|end| end > row.available_ms)
                || row.available_ms > cutoff_ms
            {
                return Err(HourError::InvalidReturn);
            }
            previous = Some(row.start_ms);
            let bucket = buckets
                .get_mut(utc_hour(row.start_ms))
                .ok_or(HourError::InvalidReturn)?;
            bucket.push(row.log_return);
        }

        let observed = || buckets.iter().filter(|bucket| bucket.count > 0);
        let hours = observed().count();
        if hours < 2 || rows.len() == hours {
            return Err(HourError::InsufficientData);
        }
        let residual_variance = observed()
            .map(|bucket| bucket.squared_deviations)
            .sum::<f64>()
            / (rows.len() - hours) as f64;
        let prior_variance = observed()
            .map(|bucket| bucket.mean.powi(2) - residual_variance / bucket.count as f64)
            .sum::<f64>()
            / hours as f64;
        if !residual_variance.is_finite() || !prior_variance.is_finite() {
            return Err(HourError::NonFiniteFit);
        }
        let prior_variance = prior_variance.max(0.0);
        let means = buckets.map(|bucket| {
            (bucket.count > 0).then(|| {
                if prior_variance == 0.0 {
                    return 0.0;
                }
                let noise = residual_variance / bucket.count as f64;
                bucket.mean / (1.0 + noise / prior_variance)
            })
        });
        Ok(Self { cutoff_ms, means })
    }

    /// Return the signed shrinkage feature for the decision's opening UTC hour.
    pub fn feature(&self, decision_ms: u64, trial: Trial) -> Result<f64, HourError> {
        if decision_ms < self.cutoff_ms {
            return Err(HourError::BeforeFit);
        }
        let mean = self
            .means
            .get(utc_hour(decision_ms))
            .copied()
            .flatten()
            .ok_or(HourError::UnseenHour)?;
        Ok(match trial {
            Trial::UtcHourPositive => mean,
            Trial::UtcHourNegative => -mean,
        })
    }
}
