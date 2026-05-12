use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Serialize;

use crate::account::AccountState;
use crate::envelope::RiskEnvelope;
use crate::intent::StrategyId;

/// Point-in-time snapshot of risk consumption across the account.
#[derive(Debug, Clone, Serialize)]
pub struct RiskSnapshot {
    pub as_of: DateTime<Utc>,
    pub account: AccountRiskSnapshot,
    pub per_strategy: Vec<StrategyRiskSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountRiskSnapshot {
    pub portfolio_equity_usd: Decimal,
    pub daily_pnl_usd: Decimal,
    pub open_position_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct StrategyRiskSnapshot {
    pub strategy_id: StrategyId,
    pub envelope: RiskEnvelope,
    pub orders_in_last_minute: u32,
    pub last_action_at: Option<DateTime<Utc>>,
}

impl RiskSnapshot {
    /// Capture a snapshot from the current state. Read-only — does not
    /// mutate timestamps or purge windows.
    pub async fn capture(state: &AccountState) -> Self {
        let now = Utc::now();
        let (daily_pnl_usd, open_position_count) = {
            let m = state.monitor.lock().await;
            (m.daily_pnl(), m.open_position_count())
        };
        let strategies = state.strategies.lock().await;
        let per_strategy = strategies
            .iter()
            .map(|(id, s)| {
                let cutoff = now - chrono::Duration::seconds(60);
                let count = s
                    .order_timestamps
                    .iter()
                    .filter(|t| **t >= cutoff)
                    .count() as u32;
                StrategyRiskSnapshot {
                    strategy_id: id.clone(),
                    envelope: s.envelope.clone(),
                    orders_in_last_minute: count,
                    last_action_at: s.last_action_at,
                }
            })
            .collect();
        Self {
            as_of: now,
            account: AccountRiskSnapshot {
                portfolio_equity_usd: state.portfolio_equity_usd,
                daily_pnl_usd,
                open_position_count,
            },
            per_strategy,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors::PositionMonitor;
    use std::str::FromStr;
    use std::sync::Arc;
    use tokio::sync::Mutex;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[tokio::test]
    async fn capture_empty_account() {
        let state = AccountState::new(d("1000"), Arc::new(Mutex::new(PositionMonitor::new())));
        let snap = RiskSnapshot::capture(&state).await;
        assert_eq!(snap.account.portfolio_equity_usd, d("1000"));
        assert_eq!(snap.account.open_position_count, 0);
        assert!(snap.per_strategy.is_empty());
    }

    #[tokio::test]
    async fn capture_with_registered_strategy() {
        let state = AccountState::new(d("1000"), Arc::new(Mutex::new(PositionMonitor::new())));
        state
            .register_strategy(
                "s1".into(),
                RiskEnvelope {
                    max_leverage: Some(10),
                    ..Default::default()
                },
            )
            .await;
        let snap = RiskSnapshot::capture(&state).await;
        assert_eq!(snap.per_strategy.len(), 1);
        assert_eq!(snap.per_strategy[0].strategy_id, "s1");
        assert_eq!(snap.per_strategy[0].envelope.max_leverage, Some(10));
    }
}
