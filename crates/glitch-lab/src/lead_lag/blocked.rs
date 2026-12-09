//! Frozen intraday and cross-day follower-block permutations for exploratory HY diagnostics.

use std::collections::BTreeSet;

use glitch_data::lead_lag::{PairReplay, PairRequest, VerifiedArchive};
use glitch_num::Dec;
use serde::{Deserialize, Serialize};

use super::{
    ClockReport, Declaration, EvidenceClass, Report, StudyError, evaluate, evaluate_clocks,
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
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockReport {
    pub declaration: BlockDeclaration,
    pub evidence_class: EvidenceClass,
    pub observed: Vec<Report>,
    pub placebos: Vec<BlockTrial>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockTrial {
    pub follower_order: Vec<usize>,
    /// Destination order, then source and receipt clocks.
    pub blocks: Vec<[ClockReport; 2]>,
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
    let observed = replays
        .iter()
        .map(|replay| evaluate(estimator, replay))
        .collect::<Result<_, _>>()?;
    let zero = Dec::parse("0").map_err(StudyError::Quantum)?;
    let placebos = declaration
        .follower_orders
        .iter()
        .map(|order| {
            let blocks = replays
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
            Ok(BlockTrial {
                follower_order: order.clone(),
                blocks,
            })
        })
        .collect::<Result<_, StudyError>>()?;
    Ok(BlockReport {
        declaration: declaration.clone(),
        evidence_class: EvidenceClass::Exploratory,
        observed,
        placebos,
    })
}
