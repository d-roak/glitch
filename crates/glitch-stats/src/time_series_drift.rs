//! Offline, fixed-sign time-series drift adjustments.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use crate::relative_drift::ReturnWindow;
use serde::{Deserialize, Serialize};

const BAR_MS: u64 = 300_000;
const HOUR_MS: u64 = 3_600_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Trial {
    #[serde(rename = "time_series_1h_positive")]
    Hours1Positive,
    #[serde(rename = "time_series_1h_negative")]
    Hours1Negative,
    #[serde(rename = "time_series_4h_positive")]
    Hours4Positive,
    #[serde(rename = "time_series_4h_negative")]
    Hours4Negative,
}

/// Fixed grid for a study to register before evaluation.
pub const TRIALS: [Trial; 4] = [
    Trial::Hours1Positive,
    Trial::Hours1Negative,
    Trial::Hours4Positive,
    Trial::Hours4Negative,
];

impl Trial {
    pub const fn lookback_ms(self) -> u64 {
        match self {
            Self::Hours1Positive | Self::Hours1Negative => HOUR_MS,
            Self::Hours4Positive | Self::Hours4Negative => 4 * HOUR_MS,
        }
    }

    fn sign(self) -> f64 {
        match self {
            Self::Hours1Positive | Self::Hours4Positive => 1.0,
            Self::Hours1Negative | Self::Hours4Negative => -1.0,
        }
    }
}

/// Caller-supplied log-return standard deviation for the same asset, source and horizon.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scale {
    pub lookback_ms: u64,
    /// Latest observation end used to estimate sigma.
    pub through_ms: u64,
    /// Time at which the estimate was observable.
    pub available_ms: u64,
    pub sigma: f64,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum DriftError {
    #[error("need a finite, observable return over the declared window at the latest bar boundary")]
    InvalidWindow,
    #[error("need a positive finite scale for the declared horizon, observable by decision")]
    InvalidScale,
    #[error("drift adjustment exceeds finite floating-point range")]
    NonFiniteAdjustment,
}

/// Validate and return a completed, causal log-return window for this trial.
pub fn window_return(
    decision_ms: u64,
    trial: Trial,
    window: ReturnWindow,
) -> Result<f64, DriftError> {
    let end_ms = decision_ms - decision_ms % BAR_MS;
    let lookback_ms = trial.lookback_ms();
    let start_ms = end_ms
        .checked_sub(lookback_ms)
        .ok_or(DriftError::InvalidWindow)?;
    if window.start_ms != start_ms
        || window.end_ms != end_ms
        || !(end_ms..=decision_ms).contains(&window.available_ms)
        || !window.log_return.is_finite()
    {
        return Err(DriftError::InvalidWindow);
    }
    Ok(window.log_return)
}

/// Compute the additive log-odds adjustment. The caller must attest that the
/// window uses contiguous completed bars and that the scale uses causal inputs
/// from the same series. A frozen training-fold scale may predate the window.
pub fn feature(
    decision_ms: u64,
    trial: Trial,
    window: ReturnWindow,
    scale: Scale,
) -> Result<f64, DriftError> {
    let log_return = window_return(decision_ms, trial, window)?;
    let end_ms = window.end_ms;
    let lookback_ms = trial.lookback_ms();
    if scale.lookback_ms != lookback_ms
        || scale.through_ms > end_ms
        || !(scale.through_ms..=decision_ms).contains(&scale.available_ms)
        || !scale.sigma.is_finite()
        || scale.sigma <= 0.0
    {
        return Err(DriftError::InvalidScale);
    }
    let adjustment = trial.sign() * (log_return / scale.sigma);
    if adjustment.is_finite() {
        Ok(adjustment)
    } else {
        Err(DriftError::NonFiniteAdjustment)
    }
}
