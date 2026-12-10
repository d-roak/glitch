//! Offline paired forecast inference. Input values are dimensionless probabilities.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::collections::BTreeMap;

use rand_chacha::{
    ChaCha20Rng,
    rand_core::{RngCore, SeedableRng},
};
use serde::{Deserialize, Serialize};

use crate::scoring::{self, LabelSource};

const DAY_MS: u64 = 86_400_000;
const NORMAL_95: f64 = 1.644_853_626_951_472_2;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrimaryLoss {
    Brier,
    LogLoss,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub trial_id: String,
    pub primary_loss: PrimaryLoss,
    pub label_source: LabelSource,
    /// Latest availability time of any information used for fitting.
    pub fit_ended_at_ms: u64,
    pub evaluation_start_ms: u64,
    pub evaluation_end_ms: u64,
    pub hac_lags: usize,
    pub bootstrap_block_days: usize,
    pub bootstrap_draws: u32,
    pub seed: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub event_id: String,
    pub label_source: LabelSource,
    pub decision_at_ms: u64,
    pub baseline_at_ms: u64,
    pub slot_start_ms: u64,
    pub slot_end_ms: u64,
    pub model: f64,
    /// Caller-supplied executable ask-implied probability, including fees.
    pub executable_baseline: f64,
    pub outcome: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub plan: Plan,
    pub rows: usize,
    pub event_clusters: usize,
    pub utc_day_clusters: usize,
    pub overlap_clusters: usize,
    pub bootstrap_blocks: usize,
    /// Kish count of overlap components, assuming perfect within-component dependence.
    pub effective_sample_size: f64,
    pub mean_difference: f64,
    pub event_cluster_se: f64,
    pub utc_day_cluster_se: f64,
    pub hac_se: f64,
    pub dm_statistic: Option<f64>,
    pub hac_upper: f64,
    pub bootstrap_upper: f64,
    pub passed: bool,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum GateError {
    #[error("invalid trial, chronological block, or inference settings")]
    InvalidPlan,
    #[error("forecast and executable baseline timestamps differ")]
    TimestampMismatch,
    #[error("invalid decision, slot, or evaluation timestamp")]
    Chronology,
    #[error("row label source does not match the declaration")]
    LabelSource,
    #[error("invalid probability")]
    Probability,
    #[error("empty event id, repeated event decision, or inconsistent event metadata")]
    InvalidEvent,
    #[error("at least one row is required on every declared UTC day")]
    MissingDay,
}

#[derive(Clone, Copy, Default)]
struct Totals {
    sum: f64,
    count: usize,
}

impl Totals {
    fn add(&mut self, other: Self) {
        self.sum += other.sum;
        self.count += other.count;
    }

    fn centered(self, mean: f64) -> f64 {
        self.sum - self.count as f64 * mean
    }

    fn mean(self) -> f64 {
        self.sum / self.count as f64
    }
}

impl Plan {
    fn days(&self) -> Result<usize, GateError> {
        let span = self
            .evaluation_end_ms
            .saturating_sub(self.evaluation_start_ms);
        let days = usize::try_from(span / DAY_MS).map_err(|_| GateError::InvalidPlan)?;
        if self.trial_id.trim().is_empty()
            || self.fit_ended_at_ms >= self.evaluation_start_ms
            || !self.evaluation_start_ms.is_multiple_of(DAY_MS)
            || !span.is_multiple_of(DAY_MS)
            || self.hac_lags == 0
            || self.bootstrap_block_days <= self.hac_lags
            || days / self.bootstrap_block_days < 16
            || !days.is_multiple_of(self.bootstrap_block_days)
            || !(500..=100_000).contains(&self.bootstrap_draws)
        {
            return Err(GateError::InvalidPlan);
        }
        Ok(days)
    }

    fn difference(&self, row: &Row) -> Result<f64, GateError> {
        if row.decision_at_ms != row.baseline_at_ms {
            return Err(GateError::TimestampMismatch);
        }
        if !(self.evaluation_start_ms..self.evaluation_end_ms).contains(&row.decision_at_ms)
            || row.slot_start_ms >= row.slot_end_ms
            || row.decision_at_ms >= row.slot_end_ms
            || row.slot_start_ms < self.evaluation_start_ms
            || row.slot_end_ms > self.evaluation_end_ms
        {
            return Err(GateError::Chronology);
        }
        if row.label_source != self.label_source {
            return Err(GateError::LabelSource);
        }
        let loss = |p| {
            scoring::probability(p).map_err(|_| GateError::Probability)?;
            Ok(match self.primary_loss {
                PrimaryLoss::Brier => scoring::brier(p, row.outcome),
                PrimaryLoss::LogLoss => scoring::log_loss(p, row.outcome),
            })
        };
        Ok(loss(row.model)? - loss(row.executable_baseline)?)
    }
}

/// One-sided 95% upper bounds. The gate requires both bounds below zero and
/// a nondegenerate HAC standard error. All floating report fields are binary64.
/// Callers are responsible for provenance, freezing the plan, and ledger writes.
pub fn evaluate(plan: &Plan, rows: &[Row]) -> Result<Report, GateError> {
    let day_count = plan.days()?;
    if day_count > rows.len() {
        return Err(GateError::MissingDay);
    }
    let mut days = vec![Totals::default(); day_count];
    let mut events = BTreeMap::new();
    let mut previous_decision = None;
    let mut intervals = Vec::with_capacity(rows.len());
    let mut total = Totals::default();
    // Fix summation order even when the caller provides unordered observations.
    let mut ordered: Vec<_> = rows.iter().collect();
    ordered.sort_unstable_by_key(|row| (row.decision_at_ms, row.event_id.as_str()));
    for row in ordered {
        let sum = plan.difference(row)?;
        let observation = Totals { sum, count: 1 };
        let metadata = (row.slot_start_ms, row.slot_end_ms, row.outcome);
        let event = events
            .entry(row.event_id.as_str())
            .or_insert((metadata, Totals::default()));
        let decision = (row.decision_at_ms, row.event_id.as_str());
        if row.event_id.trim().is_empty()
            || event.0 != metadata
            || previous_decision == Some(decision)
        {
            return Err(GateError::InvalidEvent);
        }
        previous_decision = Some(decision);
        event.1.add(observation);
        let day = (row.decision_at_ms - plan.evaluation_start_ms) / DAY_MS;
        days.get_mut(day as usize)
            .ok_or(GateError::Chronology)?
            .add(observation);
        total.add(observation);
        intervals.push((row.slot_start_ms.min(row.decision_at_ms), row.slot_end_ms));
    }
    if days.iter().any(|day| day.count == 0) {
        return Err(GateError::MissingDay);
    }

    let mean = total.mean();
    let n = total.count as f64;
    let centered: Vec<_> = days.iter().map(|day| day.centered(mean)).collect();
    let hac_se = hac_variance(&centered, plan.hac_lags).max(0.0).sqrt() / n;
    // Summation roundoff alone must not make a constant-loss sample pass.
    let has_variation = days.iter().any(|day| {
        let day_mean = day.mean();
        (day_mean - mean).abs() > 8.0 * f64::EPSILON * day_mean.abs().max(mean.abs())
    });
    let has_inference = has_variation && hac_se > 0.0;
    let hac_upper = mean + NORMAL_95 * hac_se;
    let bootstrap_upper = bootstrap_upper(plan, &days, mean)?;
    let groups = overlap_sizes(intervals);
    let overlap_weight = groups
        .iter()
        .map(|&size| (size as f64).powi(2))
        .sum::<f64>();
    Ok(Report {
        plan: plan.clone(),
        rows: rows.len(),
        event_clusters: events.len(),
        utc_day_clusters: day_count,
        overlap_clusters: groups.len(),
        bootstrap_blocks: day_count / plan.bootstrap_block_days,
        effective_sample_size: n * n / overlap_weight,
        mean_difference: mean,
        event_cluster_se: events
            .values()
            .map(|event| event.1.centered(mean).powi(2))
            .sum::<f64>()
            .sqrt()
            / n,
        utc_day_cluster_se: hac_variance(&centered, 0).sqrt() / n,
        hac_se,
        dm_statistic: has_inference
            .then(|| mean / hac_se)
            .filter(|value| value.is_finite()),
        hac_upper,
        bootstrap_upper,
        passed: has_inference && hac_upper < 0.0 && bootstrap_upper < 0.0,
    })
}

fn overlap_sizes(mut intervals: Vec<(u64, u64)>) -> Vec<usize> {
    intervals.sort_unstable();
    let mut sizes = Vec::new();
    let mut end = 0;
    for (start, stop) in intervals {
        if start >= end {
            sizes.push(1);
            end = stop;
        } else if let Some(size) = sizes.last_mut() {
            *size += 1;
            end = end.max(stop);
        }
    }
    sizes
}

pub(crate) fn hac_variance(centered: &[f64], lags: usize) -> f64 {
    let mut variance = centered.iter().map(|x| x * x).sum::<f64>();
    for lag in 1..=lags {
        let weight = 1.0 - lag as f64 / (lags + 1) as f64;
        let products = centered
            .iter()
            .zip(centered.iter().skip(lag))
            .map(|(a, b)| a * b)
            .sum::<f64>();
        variance += 2.0 * weight * products;
    }
    variance
}

fn bootstrap_upper(plan: &Plan, days: &[Totals], mean: f64) -> Result<f64, GateError> {
    let blocks: Vec<_> = days
        .chunks_exact(plan.bootstrap_block_days)
        .map(|days| {
            let mut block = Totals::default();
            for day in days {
                block.add(*day);
            }
            block
        })
        .collect();
    let mut rng = ChaCha20Rng::seed_from_u64(plan.seed);
    let count = blocks.len() as u64;
    let limit = u64::MAX - u64::MAX % count;
    let mut means = Vec::with_capacity(plan.bootstrap_draws as usize);
    for _ in 0..plan.bootstrap_draws {
        let mut sample = Totals::default();
        for _ in &blocks {
            let index = loop {
                let draw = rng.next_u64();
                if draw < limit {
                    break (draw % count) as usize;
                }
            };
            sample.add(*blocks.get(index).ok_or(GateError::InvalidPlan)?);
        }
        means.push(sample.mean());
    }
    means.sort_unstable_by(f64::total_cmp);
    let rank = (means.len() / 20).max(1);
    let lower = means.get(rank - 1).ok_or(GateError::InvalidPlan)?;
    Ok(2.0 * mean - lower)
}
