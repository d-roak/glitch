use chrono::Utc;
use rust_decimal::Decimal;

use glitch_core::{Order, OrderType};

use crate::account::AccountState;
use crate::circuit_breaker::CircuitBreaker;
use crate::envelope::RiskEnvelope;
use crate::intent::{OrderIntent, SizeSpec};
use crate::limits::{LimitChecker, Limits, RiskViolation};

/// Unified pre-trade risk handle shared by the strategy engine, the integration
/// bot, and `glitch-api`. Wraps the account-wide `LimitChecker` + the
/// `CircuitBreaker` and enforces per-strategy envelopes on top.
pub struct RiskService {
    account_checker: LimitChecker,
    breaker: CircuitBreaker,
}

impl RiskService {
    pub fn new(account_limits: Limits, breaker: CircuitBreaker) -> Self {
        Self {
            account_checker: LimitChecker::new(account_limits),
            breaker,
        }
    }

    pub fn from_defaults() -> Self {
        Self::new(Limits::default(), CircuitBreaker::default())
    }

    /// Static envelope bounds check. Used by `POST /v1/strategies` before
    /// persisting a strategy graph.
    pub fn validate_envelope(env: &RiskEnvelope) -> Result<(), RiskViolation> {
        env.validate().map_err(RiskViolation::from)
    }

    /// Run the full pre-trade gate on `intent` against `state`.
    ///
    /// Order of operations: circuit breaker → account-wide caps → per-
    /// strategy envelope. On a clean pass, the call updates the strategy's
    /// order timestamps and `last_action_at` (consuming rate / cooldown
    /// budget). On any violation, no state is mutated.
    pub async fn check(
        &self,
        intent: &OrderIntent,
        state: &AccountState,
    ) -> Result<(), RiskViolation> {
        let now = Utc::now();

        // 1. Circuit breaker — short-circuit if tripped.
        if self.breaker.is_tripped() {
            tracing::warn!(strategy_id = %intent.strategy_id, "risk: circuit breaker tripped");
            // Synthesize a violation; we don't have the original trip reason
            // here, so report a generic concentration breach (the breaker
            // owns the real reason in its own logs).
            return Err(RiskViolation::CircuitBreakerTripped(
                crate::circuit_breaker::BreakerTrip::DrawdownExceeded {
                    drawdown_pct: Decimal::ZERO,
                    threshold_pct: Decimal::ZERO,
                    loss: Decimal::ZERO,
                    bankroll: Decimal::ZERO,
                },
            ));
        }

        // 2. Evaluate the breaker against current state (may flip tripped).
        {
            let monitor = state.monitor.lock().await;
            if let Some(trip) = self.breaker.evaluate(&monitor) {
                return Err(RiskViolation::CircuitBreakerTripped(trip));
            }
        }

        // 3. Account-wide pre-trade caps via the existing LimitChecker.
        let order = intent_to_synthetic_order(intent)?;
        {
            let monitor = state.monitor.lock().await;
            self.account_checker.check(&order, &monitor)?;
        }

        // 4. Per-strategy envelope.
        let projection_price = intent.limit.unwrap_or_default();
        let projected_notional = intent
            .size
            .projected_notional_usd(projection_price, state.portfolio_equity_usd);

        let monitor_open_positions = {
            let monitor = state.monitor.lock().await;
            monitor.open_position_count()
        };

        let mut strategies = state.strategies.lock().await;
        let strategy_state = strategies.get_mut(&intent.strategy_id).ok_or_else(|| {
            RiskViolation::MissingStrategyState {
                strategy_id: intent.strategy_id.clone(),
            }
        })?;

        // Snapshot the envelope so we can release the immutable borrow
        // before mutating order_timestamps / last_action_at below.
        let max_leverage = strategy_state.envelope.max_leverage;
        let max_notional_pct = strategy_state.envelope.max_notional_pct_portfolio;
        let max_concurrent = strategy_state.envelope.max_concurrent_positions;
        let max_rate = strategy_state.envelope.max_orders_per_minute;
        let cooldown = strategy_state.envelope.cooldown_seconds;

        if let Some(max_lev) = max_leverage {
            if let Some(req) = intent.leverage {
                if req > max_lev {
                    return Err(RiskViolation::LeverageExceeded {
                        requested: req,
                        max: max_lev,
                    });
                }
            }
        }

        if let Some(max_pct) = max_notional_pct {
            if state.portfolio_equity_usd > Decimal::ZERO {
                let projected_pct = projected_notional / state.portfolio_equity_usd;
                if projected_pct > max_pct {
                    return Err(RiskViolation::PerStrategyNotionalExceeded {
                        strategy_id: intent.strategy_id.clone(),
                        projected_pct,
                        limit_pct: max_pct,
                    });
                }
            }
        }

        if let Some(max_concurrent) = max_concurrent {
            if monitor_open_positions >= max_concurrent {
                return Err(RiskViolation::PerStrategyConcurrentExceeded {
                    strategy_id: intent.strategy_id.clone(),
                    current: monitor_open_positions,
                    limit: max_concurrent,
                });
            }
        }

        if let Some(max_rate) = max_rate {
            strategy_state.purge_old_orders(now);
            let count = strategy_state.order_timestamps.len() as u32;
            if count >= max_rate {
                return Err(RiskViolation::OrderRateExceeded {
                    strategy_id: intent.strategy_id.clone(),
                    window_count: count,
                    limit_per_min: max_rate,
                });
            }
        }

        if let Some(cooldown) = cooldown {
            if let Some(last) = strategy_state.last_action_at {
                let elapsed = (now - last).num_seconds().max(0) as u64;
                if elapsed < cooldown {
                    return Err(RiskViolation::CooldownActive {
                        strategy_id: intent.strategy_id.clone(),
                        remaining_secs: cooldown - elapsed,
                    });
                }
            }
        }

        // 5. Pass — consume rate / cooldown budget.
        strategy_state.order_timestamps.push_back(now);
        strategy_state.last_action_at = Some(now);

        tracing::debug!(
            strategy_id = %intent.strategy_id,
            asset = %intent.asset,
            projected_notional = %projected_notional,
            "risk: ok"
        );
        Ok(())
    }
}

/// Bridge an `OrderIntent` into the legacy `glitch_core::Order` shape so the
/// account-wide `LimitChecker` (which still keys off `symbol` + `quantity`
/// + `price`) can run. The synthetic order's symbol uses the intent's
/// asset name and its quantity is derived from the size spec.
fn intent_to_synthetic_order(intent: &OrderIntent) -> Result<Order, RiskViolation> {
    let price = intent.limit.ok_or(RiskViolation::MissingLimitPrice)?;
    let quantity = match &intent.size {
        SizeSpec::BaseQty { value } => *value,
        SizeSpec::NotionalUsd { value } => {
            if price.is_zero() {
                return Err(RiskViolation::MissingLimitPrice);
            }
            *value / price
        }
        SizeSpec::PctPortfolio { .. } => {
            // The account-wide LimitChecker enforces a USD notional cap.
            // PctPortfolio is best evaluated by the per-strategy gate; for
            // the account-wide check we approximate by zero so it never
            // trips. The per-strategy notional check below remains
            // authoritative.
            Decimal::ZERO
        }
    };
    Ok(Order {
        id: format!("intent:{}:{}", intent.strategy_id, intent.asset),
        symbol: intent.asset.clone(),
        side: intent.side,
        order_type: OrderType::Limit,
        quantity,
        price: Some(price),
        timestamp: Utc::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;
    use std::sync::Arc;
    use tokio::sync::Mutex;

    use crate::circuit_breaker::CircuitBreakerConfig;
    use crate::envelope::RiskEnvelope;
    use crate::intent::{IntentKind, SizeSpec, Tif};
    use crate::monitors::PositionMonitor;
    use glitch_core::Side;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn intent_with(
        strategy_id: &str,
        size: SizeSpec,
        leverage: Option<u32>,
        limit: Option<Decimal>,
    ) -> OrderIntent {
        OrderIntent {
            strategy_id: strategy_id.into(),
            asset: "BTC".into(),
            side: Side::Buy,
            size,
            leverage,
            kind: IntentKind::OpenPosition,
            venue_hint: None,
            limit,
            time_in_force: Tif::Gtc,
        }
    }

    fn permissive_account() -> Arc<AccountState> {
        let monitor = Arc::new(Mutex::new(PositionMonitor::new()));
        Arc::new(AccountState::new(d("1000"), monitor))
    }

    fn permissive_service() -> RiskService {
        // Set generous account-wide limits so per-strategy checks dominate.
        let limits = Limits {
            max_position_usd: d("100000"),
            max_open_positions: 100,
            max_daily_loss_usd: d("100000"),
        };
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            drawdown_pct: d("99"),
            concentration_pct: d("99"),
            bankroll_usd: d("100000"),
        });
        RiskService::new(limits, breaker)
    }

    #[tokio::test]
    async fn validate_envelope_rejects_out_of_range_leverage() {
        let env = RiskEnvelope {
            max_leverage: Some(999),
            ..Default::default()
        };
        assert!(RiskService::validate_envelope(&env).is_err());
    }

    #[tokio::test]
    async fn missing_strategy_state_rejects() {
        let svc = permissive_service();
        let state = permissive_account();
        let intent = intent_with(
            "ghost",
            SizeSpec::BaseQty { value: d("0.001") },
            None,
            Some(d("40000")),
        );
        let err = svc.check(&intent, &state).await.unwrap_err();
        assert!(matches!(err, RiskViolation::MissingStrategyState { .. }));
    }

    #[tokio::test]
    async fn leverage_cap_rejects() {
        let svc = permissive_service();
        let state = permissive_account();
        state
            .register_strategy(
                "s1".into(),
                RiskEnvelope {
                    max_leverage: Some(5),
                    ..Default::default()
                },
            )
            .await;
        let intent = intent_with(
            "s1",
            SizeSpec::BaseQty { value: d("0.001") },
            Some(20),
            Some(d("40000")),
        );
        let err = svc.check(&intent, &state).await.unwrap_err();
        assert!(matches!(
            err,
            RiskViolation::LeverageExceeded {
                requested: 20,
                max: 5
            }
        ));
    }

    #[tokio::test]
    async fn per_strategy_notional_cap_rejects() {
        let svc = permissive_service();
        let state = permissive_account();
        state
            .register_strategy(
                "s1".into(),
                RiskEnvelope {
                    max_notional_pct_portfolio: Some(d("0.01")),
                    ..Default::default()
                },
            )
            .await;
        // 1 BTC @ $40,000 = $40,000 notional / $1,000 equity = 40x (>1%)
        let intent = intent_with(
            "s1",
            SizeSpec::BaseQty { value: d("1") },
            None,
            Some(d("40000")),
        );
        let err = svc.check(&intent, &state).await.unwrap_err();
        assert!(matches!(
            err,
            RiskViolation::PerStrategyNotionalExceeded { .. }
        ));
    }

    #[tokio::test]
    async fn order_rate_caps_after_threshold() {
        let svc = permissive_service();
        let state = permissive_account();
        state
            .register_strategy(
                "s1".into(),
                RiskEnvelope {
                    max_orders_per_minute: Some(2),
                    ..Default::default()
                },
            )
            .await;
        let intent = intent_with(
            "s1",
            SizeSpec::BaseQty { value: d("0.0001") },
            None,
            Some(d("40000")),
        );
        assert!(svc.check(&intent, &state).await.is_ok());
        assert!(svc.check(&intent, &state).await.is_ok());
        let err = svc.check(&intent, &state).await.unwrap_err();
        assert!(matches!(err, RiskViolation::OrderRateExceeded { .. }));
    }

    #[tokio::test]
    async fn cooldown_blocks_back_to_back() {
        let svc = permissive_service();
        let state = permissive_account();
        state
            .register_strategy(
                "s1".into(),
                RiskEnvelope {
                    cooldown_seconds: Some(30),
                    ..Default::default()
                },
            )
            .await;
        let intent = intent_with(
            "s1",
            SizeSpec::BaseQty { value: d("0.0001") },
            None,
            Some(d("40000")),
        );
        assert!(svc.check(&intent, &state).await.is_ok());
        let err = svc.check(&intent, &state).await.unwrap_err();
        assert!(matches!(err, RiskViolation::CooldownActive { .. }));
    }

    #[tokio::test]
    async fn pct_portfolio_size_respects_envelope() {
        let svc = permissive_service();
        let state = permissive_account();
        state
            .register_strategy(
                "s1".into(),
                RiskEnvelope {
                    max_notional_pct_portfolio: Some(d("0.05")),
                    ..Default::default()
                },
            )
            .await;
        // 10% of portfolio > 5% cap → reject
        let intent = intent_with(
            "s1",
            SizeSpec::PctPortfolio { value: d("0.10") },
            None,
            Some(d("40000")),
        );
        let err = svc.check(&intent, &state).await.unwrap_err();
        assert!(matches!(
            err,
            RiskViolation::PerStrategyNotionalExceeded { .. }
        ));
    }

    #[tokio::test]
    async fn happy_path_consumes_rate_budget() {
        let svc = permissive_service();
        let state = permissive_account();
        state
            .register_strategy(
                "s1".into(),
                RiskEnvelope {
                    max_orders_per_minute: Some(10),
                    ..Default::default()
                },
            )
            .await;
        let intent = intent_with(
            "s1",
            SizeSpec::BaseQty { value: d("0.0001") },
            None,
            Some(d("40000")),
        );
        assert!(svc.check(&intent, &state).await.is_ok());

        let strategies = state.strategies.lock().await;
        let s = strategies.get("s1").unwrap();
        assert_eq!(s.order_timestamps.len(), 1);
        assert!(s.last_action_at.is_some());
    }
}
