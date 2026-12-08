//! Report-only diagnostics for a frozen family of aligned higher-is-better scores.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use rand_chacha::{
    ChaCha20Rng,
    rand_core::{RngCore, SeedableRng},
};
use serde::{Deserialize, Serialize};

const PPM: u128 = 1_000_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Benchmark {
    MarketImpliedProbability,
    EvenProbability,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Complete ledger census, in frozen tie-breaking order.
    pub trial_ids: Vec<String>,
    pub score_unit: String,
    pub benchmark: Benchmark,
    pub cscv_blocks: usize,
    pub expected_block_length: usize,
    pub draws: u32,
    pub seed: i64,
    pub alpha_ppm: u32,
    pub fdr_ppm: u32,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    /// Scores of the declared probability forecast, in the same units as the trials.
    pub benchmark_scores: Vec<i64>,
    /// Complete columns, on the same regular chronological grid as the benchmark.
    pub trial_scores: BTreeMap<String, Vec<i64>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fraction {
    pub hits: u64,
    pub total: u64,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrialReport {
    pub is_selections: u64,
    /// Exact integer string, including sums outside the i64 range.
    pub excess_sum: String,
    pub marginal_p: Fraction,
    pub stepdown_p: Fraction,
    pub stepdown_reject: bool,
    pub bh_reject: bool,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema_version: u32,
    pub report_only: bool,
    pub floating_point_fields: [String; 0],
    pub plan: Plan,
    pub periods: usize,
    pub pbo: Fraction,
    pub reality_check: Fraction,
    pub trials: BTreeMap<String, TrialReport>,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum EvaluationError {
    #[error(
        "invalid plan: need unique nonempty trial IDs, a score unit, and valid bootstrap settings and levels"
    )]
    InvalidPlan,
    #[error("score panel must match the complete declared family on the benchmark grid")]
    IncompleteFamily,
    #[error("CSCV requires 2 to 16 even blocks with equal, nonempty coverage")]
    InvalidCscv,
}

#[allow(clippy::indexing_slicing)] // All result vectors have one entry per validated ID.
pub fn evaluate(plan: &Plan, panel: &Panel) -> Result<Report, EvaluationError> {
    let periods = panel.benchmark_scores.len();
    let ids: BTreeSet<_> = plan.trial_ids.iter().collect();
    if ids.len() < 2
        || ids.len() != plan.trial_ids.len()
        || ids.iter().any(|id| id.trim().is_empty())
        || plan.score_unit.trim().is_empty()
        || !(1..periods).contains(&plan.expected_block_length)
        || !(1..=100_000).contains(&plan.draws)
        || !(1..1_000_000).contains(&plan.alpha_ppm)
        || !(1..1_000_000).contains(&plan.fdr_ppm)
    {
        return Err(EvaluationError::InvalidPlan);
    }
    let blocks = plan.cscv_blocks;
    if !(2..=16).contains(&blocks) || !blocks.is_multiple_of(2) || !periods.is_multiple_of(blocks) {
        return Err(EvaluationError::InvalidCscv);
    }
    if panel.trial_scores.len() != ids.len() {
        return Err(EvaluationError::IncompleteFamily);
    }
    let columns = plan
        .trial_ids
        .iter()
        .map(|id| {
            panel
                .trial_scores
                .get(id)
                .filter(|column| column.len() == periods)
                .map(|column| {
                    column
                        .iter()
                        .zip(&panel.benchmark_scores)
                        .map(|(&score, &benchmark)| i128::from(score) - i128::from(benchmark))
                        .collect::<Vec<_>>()
                })
                .ok_or(EvaluationError::IncompleteFamily)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let observed: Vec<i128> = columns.iter().map(|column| column.iter().sum()).collect();
    let (pbo, selections) = cscv(&columns, &observed, blocks);
    let (marginal, stepdown, reality_hits) = bootstrap(plan, &columns, &observed);
    let total = u64::from(plan.draws) + 1;
    let bh = bh_rejections(&marginal, total, plan.fdr_ppm);
    let trials = plan
        .trial_ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            (
                id.clone(),
                TrialReport {
                    is_selections: selections[index],
                    excess_sum: observed[index].to_string(),
                    marginal_p: Fraction {
                        hits: marginal[index],
                        total,
                    },
                    stepdown_p: Fraction {
                        hits: stepdown[index],
                        total,
                    },
                    stepdown_reject: u128::from(stepdown[index]) * PPM
                        <= u128::from(total) * u128::from(plan.alpha_ppm),
                    bh_reject: bh[index],
                },
            )
        })
        .collect();
    Ok(Report {
        schema_version: 1,
        report_only: true,
        floating_point_fields: [],
        plan: plan.clone(),
        periods,
        pbo,
        reality_check: Fraction {
            hits: reality_hits,
            total,
        },
        trials,
    })
}

#[allow(clippy::indexing_slicing)] // Columns are nonempty and aligned. Winner indexes come from the trial family.
fn cscv(columns: &[Vec<i128>], observed: &[i128], blocks: usize) -> (Fraction, Vec<u64>) {
    let block_size = columns[0].len() / blocks;
    let block_sums: Vec<Vec<i128>> = columns
        .iter()
        .map(|column| {
            column
                .chunks_exact(block_size)
                .map(|block| block.iter().sum())
                .collect()
        })
        .collect();
    let mut pbo = Fraction { hits: 0, total: 0 };
    let mut selections = vec![0; columns.len()];
    let mut train = vec![0; columns.len()];
    for mask in (0..1_u32 << blocks).filter(|mask| mask.count_ones() as usize == blocks / 2) {
        for (total, sums) in train.iter_mut().zip(&block_sums) {
            *total = sums
                .iter()
                .enumerate()
                .filter(|(index, _)| mask & (1 << index) != 0)
                .map(|(_, sum)| sum)
                .sum::<i128>();
        }
        let mut winner = 0;
        for (index, &score) in train.iter().enumerate().skip(1) {
            if score > train[winner] {
                winner = index;
            }
        }
        let winner_test = observed[winner] - train[winner];
        let mut below = 0;
        let mut above = 0;
        for (&full, &in_sample) in observed.iter().zip(&train) {
            let test = full - in_sample;
            below += usize::from(test < winner_test);
            above += usize::from(test > winner_test);
        }
        // Midrank / (N + 1) <= 1/2 exactly when the winner beats no more
        // peers than beat it. This is equivalent to logit <= 0.
        pbo.hits += u64::from(below <= above);
        pbo.total += 1;
        selections[winner] += 1;
    }
    (pbo, selections)
}

#[allow(clippy::indexing_slicing)] // Row and trial indexes are generated within the validated panel dimensions.
fn bootstrap(plan: &Plan, columns: &[Vec<i128>], observed: &[i128]) -> (Vec<u64>, Vec<u64>, u64) {
    let periods = columns[0].len();
    let mut order: Vec<_> = (0..columns.len()).collect();
    order.sort_by_key(|&index| Reverse(observed[index]));
    let mut rng = ChaCha20Rng::seed_from_u64(u64::from_le_bytes(plan.seed.to_le_bytes()));
    let mut marginal = vec![1; columns.len()];
    let mut stepdown = vec![1; columns.len()];
    let mut counts = vec![0_usize; periods];
    for _ in 0..plan.draws {
        counts.fill(0);
        let mut row = uniform_below(&mut rng, periods);
        counts[row] += 1;
        for _ in 1..periods {
            row = if uniform_below(&mut rng, plan.expected_block_length) == 0 {
                uniform_below(&mut rng, periods)
            } else {
                (row + 1) % periods
            };
            counts[row] += 1;
        }
        let mut suffix_max = i128::MIN;
        for &index in order.iter().rev() {
            let resampled: i128 = columns[index]
                .iter()
                .zip(&counts)
                .map(|(value, &count)| value * count as i128)
                .sum();
            let centered = resampled - observed[index];
            marginal[index] += u64::from(centered >= observed[index]);
            suffix_max = suffix_max.max(centered);
            stepdown[index] += u64::from(suffix_max >= observed[index]);
        }
    }
    let reality_hits = stepdown[order[0]];
    let mut running_max = 0;
    for index in order {
        running_max = running_max.max(stepdown[index]);
        stepdown[index] = running_max;
    }
    (marginal, stepdown, reality_hits)
}

fn uniform_below(rng: &mut ChaCha20Rng, bound: usize) -> usize {
    let bound = bound as u64;
    let threshold = bound.wrapping_neg() % bound;
    loop {
        let sample = rng.next_u64();
        if sample >= threshold {
            return (sample % bound) as usize;
        }
    }
}

#[allow(clippy::indexing_slicing)] // Ranks and the rejection prefix are derived from the marginal vector.
fn bh_rejections(marginal: &[u64], total: u64, q_ppm: u32) -> Vec<bool> {
    let mut order: Vec<_> = (0..marginal.len()).collect();
    order.sort_by_key(|&index| marginal[index]);
    let count = order
        .iter()
        .enumerate()
        .rposition(|(rank, &index)| {
            u128::from(marginal[index]) * PPM * marginal.len() as u128
                <= (rank + 1) as u128 * u128::from(q_ppm) * u128::from(total)
        })
        .map_or(0, |rank| rank + 1);
    let mut reject = vec![false; marginal.len()];
    for &index in &order[..count] {
        reject[index] = true;
    }
    reject
}
