//! Shared timing and feature choices for a frozen Hyperliquid order-flow study.

use std::{collections::BTreeSet, iter};

use glitch_data::tick::order_flow::{MAX_BATCH_DECISIONS, Window};
use glitch_stats::order_flow_challenger::{Direction, Variant};
use glitch_stats::validation::Config;
use serde::{Deserialize, Serialize};

use crate::{
    splitter::{Fold, SplitPlan},
    study::{Cell, StudyError},
};

mod features;
mod forecasts;

pub use features::{
    OrderFlowFeatureError, OrderFlowFoldFeatures, OrderFlowInput, OrderFlowRowError,
};

pub use forecasts::{
    OrderFlowFoldForecasts, OrderFlowForecastError, OrderFlowForecastInput, OrderFlowForecastSlot,
    OrderFlowPairedRow, OrderFlowQueueProbe, OrderFlowTarget,
};

pub(super) const CONTROLS: [&str; 3] = ["executable", "no_signal", "queue_probe"];
pub(super) const EMBARGO_UNIT_MS: u64 = 600_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrderFlowStudy {
    market: String,
    horizon_ms: u64,
    pub window_ms: u64,
    pub delay_ms: u64,
    pub measured_latency_ms: u64,
    pub max_quote_gap_ms: u64,
    pub max_source_age_ms: u64,
    pub max_clock_divergence_ms: u64,
    haircut_bps: u16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    archives: Vec<ArchiveSchedule>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ArchiveSchedule {
    summary_sha256: String,
    decision_ms: Vec<u64>,
}

/// The three feature paths implemented by the delayed flow challenger.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FeatureKind {
    BboOfi,
    TradeFlow,
    IntegratedOfi,
}

impl OrderFlowStudy {
    pub fn market(&self) -> &str {
        &self.market
    }

    pub fn horizon_ms(&self) -> u64 {
        self.horizon_ms
    }

    /// Verified summary digests expected by the replay schedule, in decision order.
    pub fn archive_digests(&self) -> impl ExactSizeIterator<Item = &str> {
        self.archives
            .iter()
            .map(|archive| archive.summary_sha256.as_str())
    }

    /// Frozen decision times for a declared archive summary.
    pub fn archive_decisions(&self, summary_sha256: &str) -> Option<&[u64]> {
        self.archives
            .iter()
            .find(|schedule| schedule.summary_sha256 == summary_sha256)
            .map(|schedule| schedule.decision_ms.as_slice())
    }

    #[allow(clippy::indexing_slicing)] // Group and bin indices are bounded by the validated schedule.
    pub(super) fn split_plan(&self, config: Config) -> Result<SplitPlan, StudyError> {
        let decisions: Vec<_> = self
            .archives
            .iter()
            .flat_map(|archive| archive.decision_ms.iter().copied())
            .collect();
        let mut row = 0;
        let bins: Vec<_> = decisions
            .chunk_by(|a, b| a / EMBARGO_UNIT_MS == b / EMBARGO_UNIT_MS)
            .map(|bin| {
                let start = row;
                row += bin.len();
                start..row
            })
            .collect();
        let width = bins.len() / config.groups;
        if width == 0 {
            return Err(StudyError::OrderFlowInsufficientBins);
        }

        let folds = (config.initial_train_groups..config.groups)
            .map(|group| {
                let first_bin = group * width;
                let test_start = bins[first_bin].start;
                let test_end = if group + 1 == config.groups {
                    decisions.len()
                } else {
                    bins[(group + 1) * width].start
                };
                let test_bin_start = decisions[test_start] / EMBARGO_UNIT_MS * EMBARGO_UNIT_MS;
                // Every training decision precedes the test. The after-test
                // embargo cannot affect this expanding fold. Purge a whole
                // training bin if its last closed label reaches the first test bin.
                let kept_bins = bins[..first_bin].partition_point(|bin| {
                    decisions[bin.end - 1] + self.horizon_ms < test_bin_start
                });
                let train_end = bins[kept_bins].start;
                Fold {
                    train: (train_end > 0)
                        .then_some(0..train_end)
                        .into_iter()
                        .collect(),
                    validate: Vec::new(),
                    test: iter::once(test_start..test_end).collect(),
                }
            })
            .collect();
        Ok(SplitPlan {
            folds,
            cpcv_path_count: None,
            warning: None,
        })
    }

    pub(super) fn valid(&self) -> bool {
        !self.market.is_empty()
            && !self.market.chars().any(char::is_whitespace)
            && self.horizon_ms > 0
            && self.max_quote_gap_ms > 0
            && self.max_source_age_ms > 0
            && (1..=10_000).contains(&self.haircut_bps)
            && Window::new(
                u64::MAX,
                self.window_ms,
                self.delay_ms,
                self.measured_latency_ms,
            )
            .is_ok()
            && self.valid_archives()
    }

    fn valid_archives(&self) -> bool {
        let mut digests = BTreeSet::new();
        let mut previous = None;
        self.archives.iter().all(|archive| {
            archive.summary_sha256.len() == 64
                && archive
                    .summary_sha256
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
                && digests.insert(&archive.summary_sha256)
                && (1..=MAX_BATCH_DECISIONS).contains(&archive.decision_ms.len())
                && archive.decision_ms.iter().copied().all(|decision| {
                    let ascending = previous.is_none_or(|last| last < decision);
                    previous = Some(decision);
                    ascending
                        && decision.checked_add(self.horizon_ms).is_some()
                        && Window::new(
                            decision,
                            self.window_ms,
                            self.delay_ms,
                            self.measured_latency_ms,
                        )
                        .is_ok()
                })
        })
    }

    #[allow(clippy::float_arithmetic, clippy::disallowed_types)] // Dimensionless forecast haircut.
    pub(super) fn variant(&self, cell: &Cell) -> Option<(FeatureKind, Variant)> {
        if cell.len() != 2 {
            return None;
        }
        let feature = match cell.get("feature")?.as_str() {
            "bbo_ofi" => FeatureKind::BboOfi,
            "trade_flow" => FeatureKind::TradeFlow,
            "integrated_ofi" => FeatureKind::IntegratedOfi,
            _ => return None,
        };
        let direction = match cell.get("direction")?.as_str() {
            "continuation" => Direction::Continuation,
            "reversal" => Direction::Reversal,
            _ => return None,
        };
        Some((
            feature,
            Variant {
                direction,
                haircut: f64::from(self.haircut_bps) / 10_000.0,
            },
        ))
    }
}
