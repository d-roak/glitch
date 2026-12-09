//! Frozen 10-minute follower-block permutations for exploratory HY diagnostics.

use std::collections::BTreeSet;

use glitch_data::lead_lag::{PairReplay, PairRequest};
use glitch_num::Dec;
use serde::{Deserialize, Serialize};

use super::{
    ClockReport, Declaration, EvidenceClass, Report, StudyError, evaluate, evaluate_clocks,
};

const BIN_MS: u64 = 600_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlockDeclaration {
    pub estimator: Declaration,
    /// Chronologically ordered, UTC-aligned 10-minute bins from one capture.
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
    let estimator = &declaration.estimator;
    let quantum = estimator.quantum()?;
    declaration.validate()?;
    let first = replays.first().ok_or(StudyError::MismatchedReplay)?;
    if replays.len() != declaration.blocks.len()
        || replays
            .iter()
            .zip(&declaration.blocks)
            .any(|(replay, request)| replay.request != *request || replay.archive != first.archive)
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
