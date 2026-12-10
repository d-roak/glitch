//! UTC-day support and normal intervals for row-weighted diagnostics.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::{collections::BTreeMap, num::NonZeroUsize};

use serde::{Deserialize, Serialize};

use crate::predictive_gate::hac_variance;

pub(crate) const DAY_MS: i64 = 86_400_000;
const MIN_DAYS: usize = 30;
const NORMAL_975: f64 = 1.959_963_984_540_054;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub lower: f64,
    pub upper: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct Coverage {
    pub observed_days: usize,
    pub span_days: u64,
}

impl Coverage {
    pub(crate) fn new<T>(days: &BTreeMap<i64, T>) -> Self {
        Self {
            observed_days: days.len(),
            span_days: days
                .first_key_value()
                .zip(days.last_key_value())
                .map_or(0, |((first, _), (last, _))| last.abs_diff(*first) + 1),
        }
    }
}

pub(crate) fn center(total: f64, expected: f64) -> f64 {
    let residual = total - expected;
    // Discard residuals attributable to binary64 summation noise.
    if residual.abs() <= 8.0 * f64::EPSILON * total.abs().max(expected.abs()) {
        0.0
    } else {
        residual
    }
}

pub(crate) fn margin<I: Iterator<Item = f64>>(
    coverage: Coverage,
    lags: NonZeroUsize,
    rows: usize,
    residuals: impl FnOnce() -> I,
) -> Option<f64> {
    if coverage.observed_days as u64 != coverage.span_days
        || coverage.observed_days < MIN_DAYS
        || lags.get() > coverage.observed_days / 4
    {
        return None;
    }
    let centered = residuals().collect::<Vec<_>>();
    let variance = hac_variance(&centered, lags.get());
    (variance > 0.0).then(|| NORMAL_975 * variance.sqrt() / rows as f64)
}
