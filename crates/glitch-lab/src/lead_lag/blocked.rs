//! Frozen intraday and cross-day follower-block permutations for exploratory HY diagnostics.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless HY statistics.

use std::collections::BTreeSet;

use glitch_data::lead_lag::{PairReplay, PairRequest, VerifiedArchive};
use glitch_num::Dec;
use glitch_stats::lead_lag::TrialOutcome;
use serde::{Deserialize, Serialize};

use super::{
    Clock, ClockReport, Declaration, EvidenceClass, Outcome, Report, StudyError, evaluate,
    evaluate_clocks,
};

const BIN_MS: u64 = 600_000;
const DAY_MS: u64 = 86_400_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockDeclaration {
    pub estimator: Declaration,
    /// Chronologically ordered, UTC-aligned 10-minute bins.
    pub blocks: Vec<PairRequest>,
    /// Each row gives the source follower bin index for each destination BTC bin.
    /// The observed identity order is implicit and evaluated once.
    pub follower_orders: Vec<Vec<usize>>,
    /// Omit for a comparison with only the individual bin results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregate_statistic: Option<AggregateStatistic>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AggregateStatistic {
    MaxAbsoluteMeanSignedHyV1,
    ExhaustiveMaxAbsoluteMeanSignedHyV1,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClockAggregate {
    pub clock: Clock,
    pub lags: Vec<AggregateLag>,
    /// Available only when every lag is measured in every bin.
    pub max_absolute_mean: Option<f64>,
    pub best_lags_ms: Vec<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AggregateLag {
    pub lag_ms: i64,
    /// Equal-weight mean signed HY contrast, available only with all bins.
    pub mean_signed_score: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PermutationRank {
    pub clock: Clock,
    /// Includes the observed identity order.
    pub total_orders: usize,
    pub measured_orders: usize,
    /// Inclusive upper-tail count, available only for a complete measured census.
    pub at_least_observed: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockReport {
    pub declaration: BlockDeclaration,
    pub evidence_class: EvidenceClass,
    pub observed: Vec<Report>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_aggregate: Option<[ClockAggregate; 2]>,
    pub placebos: Vec<BlockTrial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permutation_rank: Option<[PermutationRank; 2]>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockTrial {
    pub follower_order: Vec<usize>,
    /// Destination order, then source and receipt clocks.
    pub blocks: Vec<[ClockReport; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<[ClockAggregate; 2]>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DayDeclaration {
    /// One 10-minute window per UTC day at the same time of day.
    pub comparison: BlockDeclaration,
    /// Verified archive provenance in the same order as the windows.
    pub archives: Vec<VerifiedArchive>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DayReport {
    pub comparison: BlockReport,
    pub archives: Vec<VerifiedArchive>,
}

impl BlockDeclaration {
    fn validate(&self) -> Result<(), StudyError> {
        let first = self.blocks.first().ok_or(StudyError::BlockWindows)?;
        if self.blocks.len() < 2
            || first.max_quote_gap_ms == 0
            || first.max_source_age_ms == 0
            || self.blocks.iter().any(|block| {
                !block.start_ms.is_multiple_of(BIN_MS)
                    || block.end_ms.checked_sub(block.start_ms) != Some(BIN_MS - 1)
                    || block
                        != &PairRequest {
                            start_ms: block.start_ms,
                            end_ms: block.end_ms,
                            ..*first
                        }
            })
            || self
                .blocks
                .windows(2)
                .any(|pair| matches!(pair, [a, b] if a.end_ms >= b.start_ms))
            || self
                .estimator
                .grid
                .lags_ms
                .iter()
                .any(|lag| lag.unsigned_abs() >= BIN_MS)
        {
            return Err(StudyError::BlockWindows);
        }

        let mut orders = BTreeSet::new();
        if self.follower_orders.is_empty()
            || self.follower_orders.iter().any(|order| {
                order.len() != self.blocks.len()
                    || order.iter().copied().eq(0..self.blocks.len())
                    || !order
                        .iter()
                        .copied()
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .eq(0..self.blocks.len())
                    || !orders.insert(order)
            })
        {
            return Err(StudyError::BlockOrders);
        }
        if matches!(
            self.aggregate_statistic,
            Some(AggregateStatistic::ExhaustiveMaxAbsoluteMeanSignedHyV1)
        ) && (2..=self.blocks.len()).try_fold(1_usize, usize::checked_mul)
            != orders.len().checked_add(1)
        {
            return Err(StudyError::IncompletePermutationCensus);
        }
        Ok(())
    }
}

/// Compare observed and permuted pairs within each declared bin. The follower's
/// samples move by the difference in receipt-window starts on both clocks.
/// Increments and overlap pairs never span two bins.
/// # Errors
/// Rejects invalid estimator settings, bins, orders, or mismatched replay provenance.
pub fn evaluate_blocks(
    declaration: &BlockDeclaration,
    replays: &[PairReplay],
) -> Result<BlockReport, StudyError> {
    evaluate_permutations(declaration, replays, |_| {
        replays.first().map(|first| &first.archive)
    })
}

/// Pair each BTC window with the same UTC slot from a declared follower day.
/// The comparison is descriptive and retains every order, window, clock and lag.
///
/// # Errors
/// Rejects invalid estimator settings, bins, orders, day alignment, archive
/// declarations, or mismatched replay requests or provenance.
pub fn evaluate_days(
    declaration: &DayDeclaration,
    replays: &[PairReplay],
) -> Result<DayReport, StudyError> {
    let comparison = &declaration.comparison;
    let first = comparison.blocks.first().ok_or(StudyError::DayWindows)?;
    let slot = first.start_ms % DAY_MS;
    if comparison
        .blocks
        .iter()
        .any(|bin| bin.start_ms % DAY_MS != slot)
    {
        return Err(StudyError::DayWindows);
    }
    let mut identities = BTreeSet::new();
    if declaration.archives.len() != comparison.blocks.len()
        || declaration
            .archives
            .iter()
            .any(|archive| !identities.insert(&archive.declaration_sha256))
    {
        return Err(StudyError::DayArchives);
    }
    let comparison =
        evaluate_permutations(comparison, replays, |index| declaration.archives.get(index))?;
    Ok(DayReport {
        comparison,
        archives: declaration.archives.clone(),
    })
}

fn evaluate_permutations<'a>(
    declaration: &BlockDeclaration,
    replays: &[PairReplay],
    archive_at: impl Fn(usize) -> Option<&'a VerifiedArchive>,
) -> Result<BlockReport, StudyError> {
    let estimator = &declaration.estimator;
    let quantum = estimator.quantum()?;
    declaration.validate()?;
    if replays.len() != declaration.blocks.len()
        || replays
            .iter()
            .zip(&declaration.blocks)
            .enumerate()
            .any(|(index, (replay, request))| {
                replay.request != *request || Some(&replay.archive) != archive_at(index)
            })
    {
        return Err(StudyError::MismatchedReplay);
    }
    let observed: Vec<Report> = replays
        .iter()
        .map(|replay| evaluate(estimator, replay))
        .collect::<Result<_, _>>()?;
    let observed_aggregate = declaration
        .aggregate_statistic
        .map(|statistic| statistic.summarize(estimator, observed.iter().map(|row| &row.clocks)));
    let zero = Dec::parse("0").map_err(StudyError::Quantum)?;
    let placebos: Vec<BlockTrial> = declaration
        .follower_orders
        .iter()
        .map(|order| {
            let blocks: Vec<[ClockReport; 2]> = replays
                .iter()
                .zip(order)
                .map(|(destination, &source_index)| {
                    let source = replays.get(source_index).ok_or(StudyError::BlockOrders)?;
                    let shift_ms = i128::from(destination.request.start_ms)
                        - i128::from(source.request.start_ms);
                    let quotes = destination.quotes.as_ref().zip(source.quotes.as_ref()).map(
                        |(destination, source)| {
                            (destination.btc.as_slice(), source.follower.as_slice())
                        },
                    );
                    Ok(evaluate_clocks(
                        estimator, quotes, &quantum, &zero, shift_ms,
                    ))
                })
                .collect::<Result<_, StudyError>>()?;
            let aggregate = declaration
                .aggregate_statistic
                .map(|statistic| statistic.summarize(estimator, blocks.iter()));
            Ok(BlockTrial {
                follower_order: order.clone(),
                blocks,
                aggregate,
            })
        })
        .collect::<Result<_, StudyError>>()?;
    let permutation_rank = match (declaration.aggregate_statistic, &observed_aggregate) {
        (
            Some(AggregateStatistic::ExhaustiveMaxAbsoluteMeanSignedHyV1),
            Some([source, receipt]),
        ) => Some([
            permutation_rank(source, &placebos, |[source, _]| source),
            permutation_rank(receipt, &placebos, |[_, receipt]| receipt),
        ]),
        _ => None,
    };
    Ok(BlockReport {
        declaration: declaration.clone(),
        evidence_class: EvidenceClass::Exploratory,
        observed,
        observed_aggregate,
        placebos,
        permutation_rank,
    })
}

impl AggregateStatistic {
    fn summarize<'a>(
        self,
        estimator: &Declaration,
        blocks: impl Iterator<Item = &'a [ClockReport; 2]> + Clone,
    ) -> [ClockAggregate; 2] {
        match self {
            Self::MaxAbsoluteMeanSignedHyV1 | Self::ExhaustiveMaxAbsoluteMeanSignedHyV1 => [
                mean_by_lag(
                    estimator,
                    Clock::Source,
                    blocks.clone().map(|[source, _]| source),
                ),
                mean_by_lag(
                    estimator,
                    Clock::Receipt,
                    blocks.map(|[_, receipt]| receipt),
                ),
            ],
        }
    }
}

fn permutation_rank(
    observed: &ClockAggregate,
    placebos: &[BlockTrial],
    clock: impl Fn(&[ClockAggregate; 2]) -> &ClockAggregate,
) -> PermutationRank {
    let identity = observed.max_absolute_mean;
    let mut measured_orders = usize::from(identity.is_some());
    let mut at_least_observed = measured_orders;
    for placebo in placebos {
        if let Some(maximum) = placebo
            .aggregate
            .as_ref()
            .and_then(|clocks| clock(clocks).max_absolute_mean)
        {
            measured_orders += 1;
            at_least_observed += usize::from(identity.is_some_and(|value| maximum >= value));
        }
    }
    let total_orders = placebos.len() + 1;
    PermutationRank {
        clock: observed.clock,
        total_orders,
        measured_orders,
        at_least_observed: (measured_orders == total_orders).then_some(at_least_observed),
    }
}

fn mean_by_lag<'a>(
    estimator: &Declaration,
    clock: Clock,
    blocks: impl Iterator<Item = &'a ClockReport>,
) -> ClockAggregate {
    let mut lags: Vec<_> = estimator
        .grid
        .lags_ms
        .iter()
        .map(|&lag_ms| AggregateLag {
            lag_ms,
            mean_signed_score: Some(0.0),
        })
        .collect();
    let mut count = 0.0;
    for block in blocks {
        count += 1.0;
        // All clock reports come from the same validated grid, in grid order.
        for (lag, trial) in lags.iter_mut().zip(&block.trials) {
            lag.mean_signed_score = match trial.outcome {
                Outcome::Estimated {
                    result:
                        TrialOutcome::Measured {
                            normalized_score, ..
                        },
                } => lag.mean_signed_score.map(|sum| sum + normalized_score),
                _ => None,
            };
        }
    }
    let mut max_absolute_mean: Option<f64> = Some(0.0);
    for lag in &mut lags {
        lag.mean_signed_score = lag
            .mean_signed_score
            .map(|sum| sum / count)
            .filter(|mean| mean.is_finite());
        max_absolute_mean = max_absolute_mean
            .zip(lag.mean_signed_score)
            .map(|(max, mean)| max.max(mean.abs()));
    }
    let best_lags_ms = lags
        .iter()
        .filter_map(|lag| {
            let max = max_absolute_mean?;
            let mean = lag.mean_signed_score?;
            (max > 0.0 && mean.abs().total_cmp(&max).is_eq()).then_some(lag.lag_ms)
        })
        .collect();
    ClockAggregate {
        clock,
        lags,
        max_absolute_mean,
        best_lags_ms,
    }
}
