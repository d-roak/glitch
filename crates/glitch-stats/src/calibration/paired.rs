//! Paired forecast-loss uncertainty for a frozen calibration map.

use std::{collections::BTreeMap, num::NonZeroUsize};

use serde::{Deserialize, Serialize};

use crate::{
    daily_hac::{self, Coverage, DAY_MS},
    scoring::{Dataset, brier, log_loss},
};

pub use crate::daily_hac::Interval;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairedReport {
    pub hac_lags: NonZeroUsize,
    pub observed_days: usize,
    pub span_days: u64,
    pub brier: PairedLoss,
    pub log_loss: PairedLoss,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairedLoss {
    /// Mean calibrated minus raw loss over the same rows, in binary64.
    pub mean_difference: f64,
    /// Absent with incomplete coverage, insufficient days, or degenerate variance.
    pub interval_95: Option<Interval>,
}

#[derive(Default)]
struct Day {
    rows: usize,
    brier_sum: f64,
    log_loss_sum: f64,
}

/// Both datasets have already passed scoring validation. The calibrated dataset
/// is a copy of the raw one with only the forecast probability replaced.
pub(super) fn compare(lags: NonZeroUsize, raw: &Dataset, calibrated: &Dataset) -> PairedReport {
    let mut days = BTreeMap::<i64, Day>::new();
    for (before, after) in raw.rows.iter().zip(&calibrated.rows) {
        let day = days
            .entry(before.forecast_at_ms.div_euclid(DAY_MS))
            .or_default();
        day.rows += 1;
        day.brier_sum += brier(after.model, before.outcome) - brier(before.model, before.outcome);
        day.log_loss_sum +=
            log_loss(after.model, before.outcome) - log_loss(before.model, before.outcome);
    }
    let coverage = Coverage::new(&days);
    let estimate = |sum: fn(&Day) -> f64| {
        let n = raw.rows.len();
        let mean_difference = days.values().map(sum).sum::<f64>() / n as f64;
        let interval_95 = daily_hac::margin(coverage, lags, n, || {
            days.values()
                .map(|day| daily_hac::center(sum(day), day.rows as f64 * mean_difference))
        })
        .map(|margin| Interval {
            lower: mean_difference - margin,
            upper: mean_difference + margin,
        });
        PairedLoss {
            mean_difference,
            interval_95,
        }
    };
    PairedReport {
        hac_lags: lags,
        observed_days: coverage.observed_days,
        span_days: coverage.span_days,
        brier: estimate(|day| day.brier_sum),
        log_loss: estimate(|day| day.log_loss_sum),
    }
}
