//! Paired forecast-loss uncertainty for a frozen calibration map.

use std::{collections::BTreeMap, num::NonZeroUsize};

use serde::{Deserialize, Serialize};

use crate::{
    predictive_gate::hac_variance,
    scoring::{Dataset, brier, log_loss},
};

const DAY_MS: i64 = 86_400_000;
const MIN_DAYS: usize = 30;
const NORMAL_975: f64 = 1.959_963_984_540_054;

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

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub lower: f64,
    pub upper: f64,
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
    let span_days = days
        .first_key_value()
        .zip(days.last_key_value())
        .map_or(0, |((first, _), (last, _))| last.abs_diff(*first) + 1);
    let observed_days = days.len();
    let covered = observed_days as u64 == span_days
        && observed_days >= MIN_DAYS
        && lags.get() <= observed_days / 4;

    let estimate = |sum: fn(&Day) -> f64| {
        let n = raw.rows.len() as f64;
        let mean_difference = days.values().map(sum).sum::<f64>() / n;
        let interval_95 = covered
            .then(|| {
                let centered = days
                    .values()
                    .map(|day| {
                        let total = sum(day);
                        let expected = day.rows as f64 * mean_difference;
                        let residual = total - expected;
                        // Discard residuals attributable to binary64 summation noise.
                        if residual.abs() <= 8.0 * f64::EPSILON * total.abs().max(expected.abs()) {
                            0.0
                        } else {
                            residual
                        }
                    })
                    .collect::<Vec<_>>();
                let variance = hac_variance(&centered, lags.get());
                (variance > 0.0).then(|| {
                    let margin = NORMAL_975 * variance.sqrt() / n;
                    Interval {
                        lower: mean_difference - margin,
                        upper: mean_difference + margin,
                    }
                })
            })
            .flatten();
        PairedLoss {
            mean_difference,
            interval_95,
        }
    };
    PairedReport {
        hac_lags: lags,
        observed_days,
        span_days,
        brier: estimate(|day| day.brier_sum),
        log_loss: estimate(|day| day.log_loss_sum),
    }
}
