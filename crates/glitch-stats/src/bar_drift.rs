//! Offline bar-return and relative-volume logistic challengers.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use crate::{calibration::logistic_residual, relative_drift::ReturnWindow};
use serde::{Deserialize, Serialize};

const BAR_MS: u64 = 300_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trial {
    Bar1Positive,
    Bar1Negative,
    Bar3Positive,
    Bar3Negative,
    Bar6Positive,
    Bar6Negative,
    Bar12Positive,
    Bar12Negative,
}

/// Fixed grid for a study to register before evaluation.
pub const TRIALS: [Trial; 8] = [
    Trial::Bar1Positive,
    Trial::Bar1Negative,
    Trial::Bar3Positive,
    Trial::Bar3Negative,
    Trial::Bar6Positive,
    Trial::Bar6Negative,
    Trial::Bar12Positive,
    Trial::Bar12Negative,
];

impl Trial {
    pub const fn bars(self) -> u64 {
        match self {
            Self::Bar1Positive | Self::Bar1Negative => 1,
            Self::Bar3Positive | Self::Bar3Negative => 3,
            Self::Bar6Positive | Self::Bar6Negative => 6,
            Self::Bar12Positive | Self::Bar12Negative => 12,
        }
    }

    const fn sign(self) -> f64 {
        match self {
            Self::Bar1Positive | Self::Bar3Positive | Self::Bar6Positive | Self::Bar12Positive => {
                1.0
            }
            Self::Bar1Negative | Self::Bar3Negative | Self::Bar6Negative | Self::Bar12Negative => {
                -1.0
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BarFeatures {
    pub window: ReturnWindow,
    /// When both the latest completed bar's volume and its reference were observable.
    pub volume_available_ms: u64,
    /// Latest completed bar's volume divided by the positive mean volume of the
    /// preceding 12 bars, excluding the latest bar. All bars use one asset and source.
    pub relative_volume: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub decision_ms: u64,
    pub features: BarFeatures,
    /// Baseline log odds observable at decision time.
    pub baseline_logit: f64,
    pub outcome: bool,
    pub label_available_ms: u64,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum DriftError {
    #[error("need finite return and relative volume available for the latest declared bar window")]
    InvalidFeatures,
    #[error("need ordered decisions before the cutoff and both classes observable by the cutoff")]
    InvalidTraining,
    #[error("need a finite baseline logit and a decision at or after the model cutoff")]
    InvalidForecast,
}

/// The caller must attest that all underlying bars are contiguous and that the
/// volume numerator belongs to the last bar in the return window.
pub fn features(
    decision_ms: u64,
    trial: Trial,
    input: BarFeatures,
) -> Result<[f64; 3], DriftError> {
    let end_ms = decision_ms - decision_ms % BAR_MS;
    let start_ms = end_ms
        .checked_sub(trial.bars() * BAR_MS)
        .ok_or(DriftError::InvalidFeatures)?;
    let window = input.window;
    let observable = end_ms..=decision_ms;
    if window.start_ms != start_ms
        || window.end_ms != end_ms
        || !observable.contains(&window.available_ms)
        || !observable.contains(&input.volume_available_ms)
        || !window.log_return.is_finite()
        || !input.relative_volume.is_finite()
        || input.relative_volume < 0.0
    {
        return Err(DriftError::InvalidFeatures);
    }

    let scaled_return = (window.log_return / 0.01).tanh();
    let return_sign =
        f64::from(u8::from(window.log_return > 0.0)) - f64::from(u8::from(window.log_return < 0.0));
    let volume_contrast = (input.relative_volume - 1.0) / (input.relative_volume + 1.0);
    Ok(
        [scaled_return, return_sign, scaled_return * volume_contrast]
            .map(|value| trial.sign() * value),
    )
}

#[derive(Debug)]
pub struct Model {
    trial: Trial,
    cutoff_ms: u64,
    weights: [f64; 3],
}

impl Model {
    /// Fit one asset/source pair on a caller-selected purged training fold.
    /// This API checks availability. The caller must establish the purge,
    /// label rules and provenance of the fold's predictors and baseline.
    pub fn fit(trial: Trial, cutoff_ms: u64, rows: &[Sample]) -> Result<Self, DriftError> {
        if rows
            .iter()
            .zip(rows.iter().skip(1))
            .any(|(earlier, later)| earlier.decision_ms >= later.decision_ms)
            || !rows.iter().any(|row| row.outcome)
            || !rows.iter().any(|row| !row.outcome)
        {
            return Err(DriftError::InvalidTraining);
        }

        let design = rows
            .iter()
            .map(|row| {
                if row.decision_ms >= cutoff_ms
                    || row.label_available_ms <= row.decision_ms
                    || row.label_available_ms > cutoff_ms
                    || !row.baseline_logit.is_finite()
                {
                    return Err(DriftError::InvalidTraining);
                }
                Ok((features(row.decision_ms, trial, row.features)?, row))
            })
            .collect::<Result<Vec<_>, _>>()?;

        // Mean logistic loss plus half the squared weight norm. Each predictor
        // is bounded by one, so the gradient has Lipschitz bound 1 + 3/4.
        let mut weights = [0.0; 3];
        #[allow(clippy::cast_precision_loss)]
        let count = design.len() as f64;
        for _ in 0..64 {
            let mut gradient = weights;
            for (predictors, row) in &design {
                let residual =
                    logistic_residual(row.baseline_logit + dot(weights, *predictors), row.outcome);
                for (entry, predictor) in gradient.iter_mut().zip(predictors) {
                    *entry += residual * predictor / count;
                }
            }
            for (weight, derivative) in weights.iter_mut().zip(gradient) {
                *weight = (*weight - 0.5 * derivative).max(0.0);
            }
        }
        Ok(Self {
            trial,
            cutoff_ms,
            weights,
        })
    }

    /// Return baseline log odds plus the fitted drift offset.
    pub fn logit(
        &self,
        decision_ms: u64,
        input: BarFeatures,
        baseline_logit: f64,
    ) -> Result<f64, DriftError> {
        if decision_ms < self.cutoff_ms || !baseline_logit.is_finite() {
            return Err(DriftError::InvalidForecast);
        }
        Ok(baseline_logit + dot(self.weights, features(decision_ms, self.trial, input)?))
    }
}

fn dot(left: [f64; 3], right: [f64; 3]) -> f64 {
    left.into_iter().zip(right).map(|(a, b)| a * b).sum()
}
