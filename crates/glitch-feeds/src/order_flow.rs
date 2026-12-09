//! Bind verified archive replay to a frozen study schedule.

use std::path::Path;

use glitch_collect::ticks::{
    VerifiedArchive,
    order_flow::{self, Features, FlowRequest, replay_order_flow_batch},
};

pub use glitch_lab::study::OrderFlowQueueProbe as QueueProbe;
use glitch_lab::study::{
    FeatureKind, OrderFlowForecastInput, OrderFlowInput, OrderFlowTarget, StudyDeclaration,
};

#[derive(Debug, thiserror::Error)]
pub enum OrderFlowReplayError {
    #[error("archive summary digest is absent from the frozen order-flow schedule")]
    UndeclaredArchive,
    #[error("archive summary digest mismatch: expected {expected}, verified {actual}")]
    ArchiveDigestMismatch { expected: String, actual: String },
    #[error(transparent)]
    Replay(#[from] order_flow::Error),
}

fn queue_probe_from_bbo(features: &Features<1>) -> QueueProbe {
    let snapshot = &features.cutoff_snapshot;
    let [bid] = &snapshot.book.bids;
    let [ask] = &snapshot.book.asks;
    // For positive sizes, (bid - ask) / (bid + ask) >= 0.6 iff bid >= 4 ask.
    // The symmetric down condition also includes its threshold.
    let call = if bid.size >= &ask.size * 4u64 {
        Some(true)
    } else if ask.size >= &bid.size * 4u64 {
        Some(false)
    } else {
        None
    };
    QueueProbe {
        received_ms: snapshot.receipt_ms,
        call,
    }
}

#[derive(Debug)]
pub struct OrderFlowReplayRow {
    pub decision_ms: u64,
    pub bbo: Option<Features<1>>,
    /// Absent when BBO replay cannot cover this decision.
    pub queue_probe: Option<QueueProbe>,
    pub fast_book: Option<Features<5>>,
}

impl OrderFlowReplayRow {
    /// Attach an optional caller-verified label and executable baseline to the replay row.
    pub fn forecast_input(&self, target: Option<OrderFlowTarget>) -> OrderFlowForecastInput<'_> {
        OrderFlowForecastInput {
            flow: self.feature_input(),
            queue_probe: self.queue_probe,
            target,
        }
    }

    /// Borrow the exact inputs used by the Lab fold feature preparer.
    pub fn feature_input(&self) -> OrderFlowInput<'_> {
        OrderFlowInput {
            decision_ms: self.decision_ms,
            bbo: self.bbo.as_ref().map(|features| &features.book),
            trades: self.bbo.as_ref().map(|features| &features.trades),
            fast_book: self.fast_book.as_ref().map(|features| &features.book),
        }
    }
}

#[derive(Debug)]
pub struct OrderFlowArchiveReplay {
    pub study_sha256: String,
    pub archive: VerifiedArchive,
    /// False when the declaration contains no integrated OFI cell.
    pub fast_book_requested: bool,
    pub rows: Vec<OrderFlowReplayRow>,
}

/// Replay the declared decisions for one pinned archive. The path only locates
/// the bytes. Both scans must verify the declared summary digest before any
/// features are returned. This API makes no claim about prospective provenance.
pub fn replay_order_flow_archive(
    declaration: &StudyDeclaration,
    summary_sha256: &str,
    capture: &Path,
) -> Result<OrderFlowArchiveReplay, OrderFlowReplayError> {
    let study = declaration
        .order_flow()
        .ok_or(OrderFlowReplayError::UndeclaredArchive)?;
    let decisions = study
        .archive_decisions(summary_sha256)
        .ok_or(OrderFlowReplayError::UndeclaredArchive)?;
    let requests: Vec<_> = decisions
        .iter()
        .map(|&decision_ms| FlowRequest {
            coin: study.market(),
            decision_ms,
            width_ms: study.window_ms,
            delay_ms: study.delay_ms,
            measured_latency_ms: study.measured_latency_ms,
            max_quote_gap_ms: study.max_quote_gap_ms,
            max_source_age_ms: study.max_source_age_ms,
            max_clock_divergence_ms: study.max_clock_divergence_ms,
        })
        .collect();
    let bbo = replay_order_flow_batch::<1>(capture, &requests)?;
    check_digest(summary_sha256, &bbo.archive)?;
    let fast_book_requested = declaration.cells().iter().any(|cell| {
        matches!(
            declaration.order_flow_variant(cell),
            Some((FeatureKind::IntegratedOfi, _))
        )
    });
    let mut rows: Vec<_> = bbo
        .rows
        .into_iter()
        .map(|row| OrderFlowReplayRow {
            decision_ms: row.decision_ms,
            queue_probe: row.features.as_ref().map(queue_probe_from_bbo),
            bbo: row.features,
            fast_book: None,
        })
        .collect();
    if fast_book_requested {
        let fast_book = replay_order_flow_batch::<5>(capture, &requests)?;
        check_digest(summary_sha256, &fast_book.archive)?;
        // The batch API returns one row per request in the same order.
        for (row, fast) in rows.iter_mut().zip(fast_book.rows) {
            row.fast_book = fast.features;
        }
    }
    Ok(OrderFlowArchiveReplay {
        study_sha256: declaration.sha256().to_owned(),
        archive: bbo.archive,
        fast_book_requested,
        rows,
    })
}

fn check_digest(expected: &str, archive: &VerifiedArchive) -> Result<(), OrderFlowReplayError> {
    if archive.summary_sha256 == expected {
        Ok(())
    } else {
        Err(OrderFlowReplayError::ArchiveDigestMismatch {
            expected: expected.to_owned(),
            actual: archive.summary_sha256.clone(),
        })
    }
}
