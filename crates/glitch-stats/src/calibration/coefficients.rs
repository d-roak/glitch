//! Pointwise uncertainty for the pooled Platt coefficients.

use std::{collections::BTreeMap, num::NonZeroUsize};

use serde::{Deserialize, Serialize};

use super::{log_odds, logistic_residual, sigmoid};
use crate::{
    daily_hac::{self, Coverage, DAY_MS, Interval},
    scoring::Dataset,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlattCoefficientUncertainty {
    pub hac_lags: NonZeroUsize,
    pub observed_days: usize,
    pub span_days: u64,
    pub slope_95: Option<Interval>,
    pub intercept_95: Option<Interval>,
}

#[derive(Default)]
struct Day {
    intercept_score: f64,
    slope_score: f64,
}

pub(super) fn estimate(
    lags: NonZeroUsize,
    fit: &Dataset,
    slope: f64,
    intercept: f64,
    at_bound: bool,
) -> PlattCoefficientUncertainty {
    let points = fit.rows.iter().map(|row| {
        let x = log_odds(row.model);
        let z = slope * x + intercept;
        let weight = sigmoid(z) * sigmoid(-z);
        (row, x, z, weight)
    });
    let weight_sum: f64 = points.clone().map(|(_, _, _, weight)| weight).sum();
    let mean_x = points.clone().map(|(_, x, _, w)| w * x).sum::<f64>() / weight_sum;
    let mut scatter = 0.0;
    let mut second_moment = 0.0;
    let mut days = BTreeMap::<i64, Day>::new();
    for (row, x, z, weight) in points {
        let centered_x = x - mean_x;
        scatter += weight * centered_x.powi(2);
        second_moment += weight * x.powi(2);
        let day = days
            .entry(row.forecast_at_ms.div_euclid(DAY_MS))
            .or_default();
        let residual = logistic_residual(z, row.outcome);
        day.intercept_score += residual;
        day.slope_score += centered_x * residual;
    }
    let coverage = Coverage::new(&days);
    let mut report = PlattCoefficientUncertainty {
        hac_lags: lags,
        observed_days: coverage.observed_days,
        span_days: coverage.span_days,
        slope_95: None,
        intercept_95: None,
    };
    if at_bound
        || weight_sum <= 0.0
        || !scatter.is_finite()
        || scatter <= f64::EPSILON * second_moment
    {
        return report;
    }

    // The total Hessian in centered log odds is diagonal. Project each
    // day's score through its inverse, then return to the original intercept.
    let slope_influence = |day: &Day| day.slope_score / scatter;
    let intercept_influence =
        |day: &Day| day.intercept_score / weight_sum - mean_x * slope_influence(day);
    let interval = |estimate, influence: &dyn Fn(&Day) -> f64| {
        let mean = days.values().map(influence).sum::<f64>() / days.len() as f64;
        // Influences already include the inverse total Hessian.
        daily_hac::margin(coverage, lags, 1, || {
            days.values()
                .map(|day| daily_hac::center(influence(day), mean))
        })
        .filter(|margin| margin.is_finite())
        .map(|margin| Interval {
            lower: estimate - margin,
            upper: estimate + margin,
        })
    };
    report.slope_95 = interval(slope, &slope_influence);
    report.intercept_95 = interval(intercept, &intercept_influence);
    report
}
