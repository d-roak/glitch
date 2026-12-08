//! Offline probability challenger for receipt-delayed order-flow features.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::{fmt::Display, str::FromStr};

use glitch_data::tick::order_flow::{OrderFlow, TradeFlow};
use serde::{Deserialize, Serialize};

use crate::{
    integrated_ofi::round_trip_float,
    predictive_gate::{self, GateError, Plan, Report, Row},
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Continuation,
    Reversal,
}

/// One fixed sensitivity and direction, selected before evaluation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub direction: Direction,
    pub haircut: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feature {
    pub value: f64,
    pub approximate: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub executable: Report,
    pub no_signal: Report,
    pub queue_probe: Report,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("haircut must be in (0, 1]")]
    Haircut,
    #[error("prior probability must be strictly between zero and one")]
    Probability,
    #[error("invalid flow depth or volume")]
    InvalidFlow,
    #[error(
        "flow term cannot round-trip through a statistical float or the result is out of range"
    )]
    NumericRange,
}

impl Variant {
    /// Apply a frozen additive shift to the prior log odds. The caller supplies
    /// a delayed BBO, signed trade-flow or past-only integrated OFI value.
    pub fn forecast(self, prior: f64, signal: f64) -> Result<f64, Error> {
        if !(0.0 < self.haircut && self.haircut <= 1.0) {
            return Err(Error::Haircut);
        }
        if !(0.0 < prior && prior < 1.0) {
            return Err(Error::Probability);
        }
        if !signal.is_finite() {
            return Err(Error::NumericRange);
        }
        if signal == 0.0 {
            return Ok(prior);
        }
        let signed_signal = match self.direction {
            Direction::Continuation => signal,
            Direction::Reversal => -signal,
        };
        let log_odds = prior.ln() - (-prior).ln_1p() + self.haircut * signed_signal;
        let tail = (-log_odds.abs()).exp();
        Ok(if log_odds >= 0.0 {
            1.0 / (1.0 + tail)
        } else {
            tail / (1.0 + tail)
        })
    }
}

impl Feature {
    /// Convert exact depth-normalized BBO OFI at the statistical boundary.
    pub fn from_bbo(flow: &OrderFlow<1>) -> Result<Self, Error> {
        if &flow.depth_denominator <= 0i64 {
            return Err(Error::InvalidFlow);
        }
        Ok(Self {
            value: ratio(&flow.normalized_numerators[0], &flow.depth_denominator)?,
            approximate: flow.approximate,
        })
    }

    /// Convert signed classified volume. Missing classified volume stays missing.
    pub fn from_trades(flow: &TradeFlow) -> Result<Option<Self>, Error> {
        if &flow.buy_volume < 0i64 || &flow.sell_volume < 0i64 {
            return Err(Error::InvalidFlow);
        }
        let total = flow.classified_volume();
        if &total == 0i64 {
            return Ok(None);
        }
        Ok(Some(Self {
            value: ratio(&flow.signed_volume(), &total)?,
            approximate: false,
        }))
    }
}

fn ratio<T: Display + FromStr + PartialEq>(numerator: &T, denominator: &T) -> Result<f64, Error> {
    let numerator = round_trip_float(numerator).map_err(|_| Error::NumericRange)?;
    let denominator = round_trip_float(denominator).map_err(|_| Error::NumericRange)?;
    let result = numerator / denominator;
    if !result.is_finite() || (result == 0.0 && numerator != 0.0) {
        return Err(Error::NumericRange);
    }
    Ok(result)
}

/// Score all controls using the paired gate's one-sided 95% upper bounds.
/// Calls must be in row order and derived from matched delayed observations
/// using the existing inclusive queue-probe thresholds. `None` is a covered
/// abstention. The caller retains uncovered rows separately in the census.
pub fn compare(
    plan: &Plan,
    rows: &[Row],
    queue_calls: &[Option<bool>],
) -> Result<Comparison, ComparisonError> {
    if rows.len() != queue_calls.len() {
        return Err(ComparisonError::UnmatchedControl);
    }
    let executable = predictive_gate::evaluate(plan, rows)?;
    let mut matched = rows.to_vec();
    for row in &mut matched {
        row.executable_baseline = 0.5;
    }
    let no_signal = predictive_gate::evaluate(plan, &matched)?;
    for (row, call) in matched.iter_mut().zip(queue_calls) {
        row.executable_baseline = call.map_or(0.5, f64::from);
    }
    let queue_probe = predictive_gate::evaluate(plan, &matched)?;
    Ok(Comparison {
        executable,
        no_signal,
        queue_probe,
    })
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ComparisonError {
    #[error("each forecast row requires a matched queue-probe call or abstention")]
    UnmatchedControl,
    #[error(transparent)]
    Gate(#[from] GateError),
}
