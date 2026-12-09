//! Shared timing and feature choices for a frozen Hyperliquid order-flow study.

use glitch_data::tick::order_flow::Window;
use glitch_stats::order_flow_challenger::{Direction, Variant};
use serde::{Deserialize, Serialize};

use crate::study::Cell;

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
