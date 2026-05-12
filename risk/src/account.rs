use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use tokio::sync::Mutex;

use crate::envelope::RiskEnvelope;
use crate::intent::StrategyId;
use crate::monitors::PositionMonitor;

/// Per-strategy runtime risk state. Tracks the envelope plus the rolling
/// metadata `RiskService::check` needs to enforce rate and cooldown limits.
#[derive(Debug, Clone)]
pub struct StrategyRiskState {
    pub envelope: RiskEnvelope,
    pub order_timestamps: VecDeque<DateTime<Utc>>,
    pub last_action_at: Option<DateTime<Utc>>,
}

impl StrategyRiskState {
    pub fn new(envelope: RiskEnvelope) -> Self {
        Self {
            envelope,
            order_timestamps: VecDeque::new(),
            last_action_at: None,
        }
    }

    /// Drop entries older than one minute relative to `now`.
    pub fn purge_old_orders(&mut self, now: DateTime<Utc>) {
        let cutoff = now - chrono::Duration::seconds(60);
        while let Some(front) = self.order_timestamps.front() {
            if *front < cutoff {
                self.order_timestamps.pop_front();
            } else {
                break;
            }
        }
    }
}

/// Account-wide risk state shared by `RiskService`.
///
/// Holds the (shared) position monitor and a registry of per-strategy
/// envelopes + rate state. `RiskService::check` reads from this and updates
/// the rate/cooldown bookkeeping on a successful pass.
pub struct AccountState {
    pub portfolio_equity_usd: Decimal,
    pub monitor: Arc<Mutex<PositionMonitor>>,
    pub strategies: Mutex<HashMap<StrategyId, StrategyRiskState>>,
}

impl AccountState {
    pub fn new(portfolio_equity_usd: Decimal, monitor: Arc<Mutex<PositionMonitor>>) -> Self {
        Self {
            portfolio_equity_usd,
            monitor,
            strategies: Mutex::new(HashMap::new()),
        }
    }

    /// Register or replace the envelope for `strategy_id`. Existing rate /
    /// cooldown bookkeeping is preserved.
    pub async fn register_strategy(&self, strategy_id: StrategyId, envelope: RiskEnvelope) {
        let mut strategies = self.strategies.lock().await;
        strategies
            .entry(strategy_id)
            .and_modify(|s| s.envelope = envelope.clone())
            .or_insert_with(|| StrategyRiskState::new(envelope));
    }
}
