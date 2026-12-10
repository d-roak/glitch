//! Expiry-conditioned Platt fits with a predeclared pooled weight.

use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

use super::{
    Config, Error, MAX_INTERCEPT, MAX_SLOPE, PairedReport, PlattCoefficientUncertainty,
    apply_platt, coefficients, fit_platt, score_pair_by_row, validate_fit,
};
use crate::scoring::{self, Dataset};

/// Scheduled contract expiry and the timestamp at which that schedule was known.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Expiry {
    pub known_at_ms: i64,
    pub scheduled_at_ms: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExpiryConfig {
    /// Positive, strictly increasing inclusive bounds. The last bucket is unbounded.
    pub upper_bounds_ms: Vec<u64>,
    pub min_fit_rows: NonZeroUsize,
    pub pooled_prior_rows: NonZeroUsize,
    pub coefficient_hac_lags: NonZeroUsize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlattCoefficients {
    pub slope: f64,
    pub intercept: f64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExpiryBucket {
    pub upper_bound_ms: Option<u64>,
    pub fit_rows: usize,
    pub test_rows: usize,
    pub local: Option<PlattCoefficients>,
    /// Intervals describe the unshrunk local fit, when identifiable.
    pub local_uncertainty: Option<PlattCoefficientUncertainty>,
    pub local_weight: f64,
    pub applied: PlattCoefficients,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExpiryReport {
    pub declaration: ExpiryConfig,
    pub cutoff_ms: i64,
    pub pooled: PlattCoefficients,
    pub buckets: Vec<ExpiryBucket>,
    pub before: scoring::Report,
    pub after: scoring::Report,
    pub paired: Option<PairedReport>,
}

impl ExpiryConfig {
    fn assignments(&self, data: &Dataset, expiry: &[Expiry]) -> Result<Vec<usize>, Error> {
        if data.rows.len() != expiry.len() {
            return Err(Error::ExpiryMetadata);
        }
        data.rows
            .iter()
            .zip(expiry)
            .map(|(row, schedule)| {
                if schedule.known_at_ms < 0
                    || schedule.known_at_ms > row.forecast_at_ms
                    || schedule.scheduled_at_ms <= row.forecast_at_ms
                {
                    return Err(Error::ExpiryMetadata);
                }
                let remaining_ms = schedule.scheduled_at_ms.abs_diff(row.forecast_at_ms);
                Ok(self
                    .upper_bounds_ms
                    .partition_point(|&bound| bound < remaining_ms))
            })
            .collect()
    }
}

/// Each metadata slice must follow its dataset's row order. Scheduled expiry
/// must come from a forecast-time snapshot, independently of label availability.
pub fn evaluate_expiry_platt(
    config: &Config,
    declaration: &ExpiryConfig,
    (fit, fit_expiry): (&Dataset, &[Expiry]),
    (test, test_expiry): (&Dataset, &[Expiry]),
) -> Result<ExpiryReport, Error> {
    if declaration
        .upper_bounds_ms
        .first()
        .is_none_or(|&bound| bound == 0)
        || !declaration
            .upper_bounds_ms
            .is_sorted_by(|left, right| left < right)
    {
        return Err(Error::ExpiryBounds);
    }
    validate_fit(config, fit)?;
    let (slope, intercept) = fit_platt(fit)?;
    let pooled = PlattCoefficients { slope, intercept };
    let bucket_bounds = declaration
        .upper_bounds_ms
        .iter()
        .copied()
        .map(Some)
        .chain([None]);
    let mut groups = vec![
        Dataset {
            rows: Vec::new(),
            label_source: fit.label_source,
        };
        declaration.upper_bounds_ms.len() + 1
    ];
    let mut test_counts = vec![0; groups.len()];
    for (row, bucket) in fit
        .rows
        .iter()
        .zip(declaration.assignments(fit, fit_expiry)?)
    {
        groups
            .get_mut(bucket)
            .ok_or(Error::ExpiryMetadata)?
            .rows
            .push(row.clone());
    }
    let test_assignments = declaration.assignments(test, test_expiry)?;
    for &bucket in &test_assignments {
        *test_counts.get_mut(bucket).ok_or(Error::ExpiryMetadata)? += 1;
    }
    let buckets = groups
        .iter()
        .zip(test_counts)
        .zip(bucket_bounds)
        .map(|((group, test_rows), upper_bound_ms)| {
            fit_bucket(declaration, &pooled, group, test_rows, upper_bound_ms)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (before, after, paired) = score_pair_by_row(config, test, |index, probability| {
        let map = test_assignments
            .get(index)
            .and_then(|&bucket| buckets.get(bucket))
            .ok_or(Error::ExpiryMetadata)?;
        apply_platt(probability, map.applied.slope, map.applied.intercept)
    })?;
    Ok(ExpiryReport {
        declaration: declaration.clone(),
        cutoff_ms: config.cutoff_ms,
        pooled,
        buckets,
        before,
        after,
        paired,
    })
}

fn fit_bucket(
    declaration: &ExpiryConfig,
    pooled: &PlattCoefficients,
    group: &Dataset,
    test_rows: usize,
    upper_bound_ms: Option<u64>,
) -> Result<ExpiryBucket, Error> {
    let fit_rows = group.rows.len();
    let mut bucket = ExpiryBucket {
        upper_bound_ms,
        fit_rows,
        test_rows,
        local: None,
        local_uncertainty: None,
        local_weight: 0.0,
        applied: pooled.clone(),
    };
    if fit_rows < declaration.min_fit_rows.get() {
        return Ok(bucket);
    }
    let (slope, intercept) = match fit_platt(group) {
        Ok(fit) => fit,
        Err(Error::UnidentifiedPlatt) => return Ok(bucket),
        Err(error) => return Err(error),
    };
    let weight = fit_rows as f64 / (fit_rows as f64 + declaration.pooled_prior_rows.get() as f64);
    bucket.local_weight = weight;
    bucket.applied = PlattCoefficients {
        slope: weight * slope + (1.0 - weight) * pooled.slope,
        intercept: weight * intercept + (1.0 - weight) * pooled.intercept,
    };
    bucket.local = Some(PlattCoefficients { slope, intercept });
    bucket.local_uncertainty = Some(coefficients::estimate(
        declaration.coefficient_hac_lags,
        group,
        slope,
        intercept,
        slope == 0.0 || slope == MAX_SLOPE || intercept.abs() == MAX_INTERCEPT,
    ));
    Ok(bucket)
}
