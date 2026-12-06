//! Monte Carlo upper-tail tests over exchangeable blocks of a regular panel.

use std::collections::BTreeMap;

use rand_chacha::{
    ChaCha20Rng,
    rand_core::{RngCore, SeedableRng},
};
use serde::{Deserialize, Serialize};

const DAY_MS: u64 = 86_400_000;
const MILLION: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockMode {
    Continuous,
    WithinUtcDay,
    WholeUtcDays,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Matching {
    Unrestricted {},
    /// One frozen, pre-outcome intensity bin per source block, in time order.
    Intensity {
        bins: Vec<u32>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PermutationPlan {
    pub trial_id: String,
    pub score_unit: String,
    pub seed: u64,
    pub draws: u32,
    pub alpha_ppm: u32,
    pub first_bar_ms: u64,
    pub bar_ms: u64,
    pub rows_per_block: usize,
    pub label_horizon_ms: u64,
    pub mode: BlockMode,
    pub matching: Matching,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PermutationReport {
    pub plan: PermutationPlan,
    pub rows: usize,
    pub observed_gain: i64,
    pub null_gains: Vec<i64>,
    pub p_numerator: u64,
    pub p_denominator: u64,
    pub reject_null: bool,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum PermutationError {
    #[error("invalid trial id, score unit, draw count or significance level")]
    InvalidTest,
    #[error("invalid block length, cadence, horizon, or panel coverage")]
    InvalidBlocks,
    #[error("intensity matching needs exactly one bin per block")]
    InvalidMatching,
    #[error("no stratum has two exchangeable blocks")]
    NoExchangeableBlocks,
    #[error("gain unavailable for the observed ordering")]
    MissingObservedGain,
    #[error("gain unavailable for permutation {0}")]
    MissingNullGain(u32),
}

impl PermutationPlan {
    pub fn validate(&self, rows: usize) -> Result<(), PermutationError> {
        self.groups(rows).map(|_| ())
    }

    fn groups(&self, rows: usize) -> Result<Vec<Vec<usize>>, PermutationError> {
        use PermutationError::InvalidBlocks;
        if self.trial_id.trim().is_empty()
            || self.score_unit.trim().is_empty()
            || self.draws < 1_000
            || !(1..1_000_000).contains(&self.alpha_ppm)
        {
            return Err(PermutationError::InvalidTest);
        }
        let block_ms = u64::try_from(self.rows_per_block)
            .ok()
            .and_then(|length| length.checked_mul(self.bar_ms))
            .filter(|&length| self.label_horizon_ms > 0 && length >= self.label_horizon_ms)
            .ok_or(InvalidBlocks)?;
        let block_count = rows / self.rows_per_block;
        if block_count < 2 || !rows.is_multiple_of(self.rows_per_block) {
            return Err(InvalidBlocks);
        }
        let end_ms = u64::try_from(block_count)
            .ok()
            .and_then(|count| count.checked_mul(block_ms))
            .and_then(|span| self.first_bar_ms.checked_add(span))
            .ok_or(InvalidBlocks)?;
        let bins = match &self.matching {
            Matching::Unrestricted {} => None,
            Matching::Intensity { bins } if bins.len() == block_count => Some(bins.as_slice()),
            Matching::Intensity { .. } => return Err(PermutationError::InvalidMatching),
        };
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (index, start) in (self.first_bar_ms..end_ms)
            .step_by(usize::try_from(block_ms).map_err(|_| InvalidBlocks)?)
            .enumerate()
        {
            let day = match self.mode {
                BlockMode::Continuous => 0,
                BlockMode::WithinUtcDay => {
                    let day = start / DAY_MS;
                    if (start + block_ms - 1) / DAY_MS != day {
                        return Err(InvalidBlocks);
                    }
                    day
                }
                BlockMode::WholeUtcDays => {
                    if block_ms != DAY_MS || !start.is_multiple_of(DAY_MS) {
                        return Err(InvalidBlocks);
                    }
                    0
                }
            };
            let bin = bins.and_then(|bins| bins.get(index)).copied().unwrap_or(0);
            groups.entry((day, bin)).or_default().push(index);
        }
        if groups.values().all(|group| group.len() < 2) {
            return Err(PermutationError::NoExchangeableBlocks);
        }
        Ok(groups.into_values().collect())
    }
}

/// Evaluate the same frozen gain function on the observed ordering and each null draw.
/// The callback receives the source label row for every destination row. Higher gains
/// are better. It must keep predictions and baseline fixed, recompute both scores against
/// the supplied label order, and return a gain in the same integer units on every call.
pub fn blocked_permutation(
    plan: &PermutationPlan,
    rows: usize,
    mut score_gain: impl FnMut(&[usize]) -> Option<i64>,
) -> Result<PermutationReport, PermutationError> {
    let groups = plan.groups(rows)?;
    let mut order: Vec<_> = (0..rows).collect();
    let observed_gain = score_gain(&order).ok_or(PermutationError::MissingObservedGain)?;
    let mut rng = ChaCha20Rng::seed_from_u64(plan.seed);
    let mut p_numerator = 1_u64;
    let mut null_gains = Vec::new();
    for draw in 1..=plan.draws {
        for group in &groups {
            let mut sources = group.clone();
            for index in (1..sources.len()).rev() {
                let bound = index as u64 + 1;
                // Rejection sampling avoids modulo bias without a platform-dependent RNG API.
                let threshold = bound.wrapping_neg() % bound;
                let sampled = loop {
                    let sample = rng.next_u64();
                    if sample >= threshold {
                        break (sample % bound) as usize;
                    }
                };
                sources.swap(index, sampled);
            }
            for (&destination, source) in group.iter().zip(sources) {
                let target = destination * plan.rows_per_block;
                let first = source * plan.rows_per_block;
                let slots = order
                    .get_mut(target..target + plan.rows_per_block)
                    .ok_or(PermutationError::InvalidBlocks)?;
                for (slot, row) in slots.iter_mut().zip(first..) {
                    *slot = row;
                }
            }
        }
        let gain = score_gain(&order).ok_or(PermutationError::MissingNullGain(draw))?;
        p_numerator += u64::from(gain >= observed_gain);
        null_gains.push(gain);
    }
    let p_denominator = u64::from(plan.draws) + 1;
    Ok(PermutationReport {
        plan: plan.clone(),
        rows,
        observed_gain,
        null_gains,
        p_numerator,
        p_denominator,
        reject_null: p_numerator * MILLION <= u64::from(plan.alpha_ppm) * p_denominator,
    })
}
