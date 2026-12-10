//! Assemble matched held-out rows for the paired probability gate.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use glitch_stats::{
    integrated_ofi,
    order_flow_challenger::{self, Feature, Variant},
    predictive_gate::Row,
    scoring::LabelSource,
};
use serde::{Deserialize, Serialize};

use crate::{
    splitter::Fold,
    study::{Cell, OrderFlowFeatureError, OrderFlowInput, OrderFlowRowError, StudyDeclaration},
};

/// A covered queue observation. An empty call is a covered abstention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderFlowQueueProbe {
    pub received_ms: u64,
    /// `Some(true)` calls up and `Some(false)` calls down.
    pub call: Option<bool>,
}

/// Caller-supplied label and decision-time executable probability.
/// The probability is a dimensionless binary64 value and includes fees.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrderFlowTarget {
    pub decision_ms: u64,
    pub event_id: String,
    pub slot_start_ms: u64,
    pub slot_end_ms: u64,
    pub baseline_at_ms: u64,
    pub executable_baseline: f64,
    pub outcome: bool,
}

#[derive(Debug)]
pub struct OrderFlowForecastInput<'a> {
    pub flow: OrderFlowInput<'a>,
    pub queue_probe: Option<OrderFlowQueueProbe>,
    pub target: Option<OrderFlowTarget>,
}

#[derive(Debug)]
pub struct OrderFlowPairedRow {
    pub forecast: Row,
    pub queue_call: Option<bool>,
    pub approximate: bool,
}

#[derive(Debug)]
pub enum OrderFlowForecastSlot {
    Paired(OrderFlowPairedRow),
    MissingFeature,
    MissingTarget,
    MissingQueue,
    InvalidFeature(OrderFlowRowError),
    InvalidForecast(order_flow_challenger::Error),
}

#[derive(Debug)]
pub struct OrderFlowFoldForecasts {
    pub fold: Fold,
    /// Slots align with the fold's original test indices. A failed
    /// integrated OFI fit preserves the fold and its indices.
    pub rows: Result<Vec<OrderFlowForecastSlot>, integrated_ofi::Error>,
}

#[derive(Debug, thiserror::Error)]
pub enum OrderFlowForecastError {
    #[error(transparent)]
    Feature(#[from] OrderFlowFeatureError),
    #[error("invalid target timing, event ID, or prior probability at schedule index {index}")]
    InvalidTarget { index: usize },
    #[error("queue probe is too late or stale at schedule index {index}")]
    InvalidQueue { index: usize },
}

impl StudyDeclaration {
    /// Match caller-verified labels and controls to a declared cell. Preserve the
    /// source label and every held-out slot for a later scorer. This checks
    /// alignment and chronology, while provenance belongs at the archive boundary.
    #[allow(clippy::indexing_slicing)] // Folds index the matched input schedule.
    pub fn order_flow_forecasts(
        &self,
        cell: &Cell,
        label_source: LabelSource,
        inputs: &[OrderFlowForecastInput<'_>],
    ) -> Result<Vec<OrderFlowFoldForecasts>, OrderFlowForecastError> {
        let (_, variant) = self
            .order_flow_variant(cell)
            .ok_or(OrderFlowFeatureError::UndeclaredCell)?;
        let study = self
            .order_flow()
            .ok_or(OrderFlowFeatureError::UndeclaredCell)?;
        let features = inputs.iter().map(|input| input.flow).collect::<Vec<_>>();
        let folds = self.order_flow_features(cell, &features)?;

        for (index, input) in inputs.iter().enumerate() {
            let decision_ms = input.flow.decision_ms;
            if let Some(target) = &input.target
                && !target.valid(decision_ms, study.horizon_ms())
            {
                return Err(OrderFlowForecastError::InvalidTarget { index });
            }
            if let Some(queue) = input.queue_probe
                && !(decision_ms - study.delay_ms)
                    .checked_sub(queue.received_ms)
                    .is_some_and(|age| age <= study.max_quote_gap_ms)
            {
                return Err(OrderFlowForecastError::InvalidQueue { index });
            }
        }

        Ok(folds
            .into_iter()
            .map(|prepared| {
                let rows = prepared.features.map(|features| {
                    let indices = prepared.fold.test.iter().cloned().flatten();
                    indices
                        .zip(features)
                        .map(|(index, feature)| inputs[index].pair(label_source, variant, feature))
                        .collect()
                });
                OrderFlowFoldForecasts {
                    fold: prepared.fold,
                    rows,
                }
            })
            .collect())
    }
}

impl OrderFlowTarget {
    fn valid(&self, decision_ms: u64, horizon_ms: u64) -> bool {
        self.decision_ms == decision_ms
            && self.baseline_at_ms == decision_ms
            && !self.event_id.trim().is_empty()
            && self.slot_start_ms < self.slot_end_ms
            && decision_ms < self.slot_end_ms
            && self.slot_end_ms <= decision_ms + horizon_ms
            && 0.0 < self.executable_baseline
            && self.executable_baseline < 1.0
    }

    fn gate_row(&self, label_source: LabelSource, model: f64) -> Row {
        Row {
            event_id: self.event_id.clone(),
            label_source,
            decision_at_ms: self.decision_ms,
            baseline_at_ms: self.baseline_at_ms,
            slot_start_ms: self.slot_start_ms,
            slot_end_ms: self.slot_end_ms,
            model,
            executable_baseline: self.executable_baseline,
            outcome: self.outcome,
        }
    }
}

impl OrderFlowForecastInput<'_> {
    fn pair(
        &self,
        label_source: LabelSource,
        variant: Variant,
        feature: Result<Option<Feature>, OrderFlowRowError>,
    ) -> OrderFlowForecastSlot {
        let feature = match feature {
            Ok(Some(feature)) => feature,
            Ok(None) => return OrderFlowForecastSlot::MissingFeature,
            Err(error) => return OrderFlowForecastSlot::InvalidFeature(error),
        };
        let Some(target) = &self.target else {
            return OrderFlowForecastSlot::MissingTarget;
        };
        let Some(queue_probe) = self.queue_probe else {
            return OrderFlowForecastSlot::MissingQueue;
        };
        match variant.forecast(target.executable_baseline, feature.value) {
            Ok(model) => OrderFlowForecastSlot::Paired(OrderFlowPairedRow {
                forecast: target.gate_row(label_source, model),
                queue_call: queue_probe.call,
                approximate: feature.approximate,
            }),
            Err(error) => OrderFlowForecastSlot::InvalidForecast(error),
        }
    }
}
