use rust_decimal::Decimal;
use thiserror::Error;

use glitch_core::{Order, Side};

use crate::circuit_breaker::BreakerTrip;
use crate::envelope::EnvelopeError;
use crate::intent::StrategyId;
use crate::monitors::PositionMonitor;

/// Hard risk limits (all values in USD).
pub struct Limits {
    /// Maximum notional value of a single position.
    pub max_position_usd: Decimal,
    /// Maximum number of simultaneously open positions.
    pub max_open_positions: usize,
    /// Maximum daily realized loss before all trading is halted.
    pub max_daily_loss_usd: Decimal,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_position_usd: Decimal::from(50u32),
            max_open_positions: 5,
            max_daily_loss_usd: Decimal::from(150u32),
        }
    }
}

/// Unified pre-trade risk violation. Used by both the legacy `LimitChecker`
/// (account-wide caps) and the new `RiskService` (per-strategy envelope
/// checks) so callers see one error type.
#[derive(Debug, Error)]
pub enum RiskViolation {
    // ── Account-wide caps (from `LimitChecker`) ────────────────────────
    #[error("position size limit exceeded: projected notional ${projected:.2} > max ${limit:.2} for {symbol}")]
    PositionSizeExceeded {
        symbol: String,
        projected: Decimal,
        limit: Decimal,
    },
    #[error("open position limit exceeded: already {current} open positions (max {limit})")]
    OpenPositionLimitExceeded { current: usize, limit: usize },
    #[error("daily loss limit exceeded: realized loss ${loss:.2} >= limit ${limit:.2}")]
    DailyLossLimitExceeded { loss: Decimal, limit: Decimal },
    #[error("order price required for market-value limit check on {symbol}")]
    MissingPrice { symbol: String },

    // ── Per-strategy envelope (from `RiskService`) ─────────────────────
    #[error("leverage limit exceeded: requested {requested}x > max {max}x")]
    LeverageExceeded { requested: u32, max: u32 },
    #[error(
        "per-strategy notional cap exceeded for {strategy_id}: projected {projected_pct:.4} of portfolio > limit {limit_pct:.4}"
    )]
    PerStrategyNotionalExceeded {
        strategy_id: StrategyId,
        projected_pct: Decimal,
        limit_pct: Decimal,
    },
    #[error(
        "per-strategy concurrent positions exceeded for {strategy_id}: {current} open >= max {limit}"
    )]
    PerStrategyConcurrentExceeded {
        strategy_id: StrategyId,
        current: usize,
        limit: usize,
    },
    #[error(
        "order rate exceeded for {strategy_id}: {window_count} orders in last 60s >= max {limit_per_min}/min"
    )]
    OrderRateExceeded {
        strategy_id: StrategyId,
        window_count: u32,
        limit_per_min: u32,
    },
    #[error("cooldown active for {strategy_id}: {remaining_secs}s remaining")]
    CooldownActive {
        strategy_id: StrategyId,
        remaining_secs: u64,
    },
    #[error("circuit breaker tripped: {0}")]
    CircuitBreakerTripped(#[from] BreakerTrip),
    #[error("invalid risk envelope: {0}")]
    InvalidEnvelope(#[from] EnvelopeError),
    #[error("no risk state registered for strategy {strategy_id}")]
    MissingStrategyState { strategy_id: StrategyId },
    #[error("order intent missing limit price required for notional projection")]
    MissingLimitPrice,
}

/// Pre-trade risk gate.  Call [`LimitChecker::check`] before submitting any order.
pub struct LimitChecker {
    limits: Limits,
}

impl LimitChecker {
    pub fn new(limits: Limits) -> Self {
        Self { limits }
    }

    /// Check `order` against hard limits using the current state of `monitor`.
    ///
    /// Returns `Ok(())` if the order is safe to submit, or a [`RiskViolation`]
    /// describing the breach.  Also emits a `tracing::warn!` event on violation.
    pub fn check(&self, order: &Order, monitor: &PositionMonitor) -> Result<(), RiskViolation> {
        // 1. Daily loss limit — block everything once breached.
        let daily_pnl = monitor.daily_pnl();
        if -daily_pnl >= self.limits.max_daily_loss_usd {
            let violation = RiskViolation::DailyLossLimitExceeded {
                loss: -daily_pnl,
                limit: self.limits.max_daily_loss_usd,
            };
            tracing::warn!(
                order_id = %order.id,
                symbol = %order.symbol,
                daily_pnl = %daily_pnl,
                limit = %self.limits.max_daily_loss_usd,
                "risk violation: daily loss limit exceeded"
            );
            return Err(violation);
        }

        // 2. Position size limit — uses the order price as a proxy for fair value.
        let price = order.price.ok_or_else(|| RiskViolation::MissingPrice {
            symbol: order.symbol.clone(),
        })?;

        let current_qty = monitor.net_qty(&order.symbol);
        let projected_qty = match order.side {
            Side::Buy => current_qty + order.quantity,
            Side::Sell => current_qty - order.quantity,
        };
        let projected_value = projected_qty.abs() * price;

        if projected_value > self.limits.max_position_usd {
            let violation = RiskViolation::PositionSizeExceeded {
                symbol: order.symbol.clone(),
                projected: projected_value,
                limit: self.limits.max_position_usd,
            };
            tracing::warn!(
                order_id = %order.id,
                symbol = %order.symbol,
                projected_value = %projected_value,
                limit = %self.limits.max_position_usd,
                "risk violation: position size limit exceeded"
            );
            return Err(violation);
        }

        // 3. Concurrent open positions — only fires when opening a new symbol.
        let is_new_symbol = monitor.net_qty(&order.symbol) == Decimal::ZERO;
        if is_new_symbol {
            let open = monitor.open_position_count();
            if open >= self.limits.max_open_positions {
                let violation = RiskViolation::OpenPositionLimitExceeded {
                    current: open,
                    limit: self.limits.max_open_positions,
                };
                tracing::warn!(
                    order_id = %order.id,
                    symbol = %order.symbol,
                    open_positions = open,
                    limit = self.limits.max_open_positions,
                    "risk violation: open position limit exceeded"
                );
                return Err(violation);
            }
        }

        Ok(())
    }
}

impl Default for LimitChecker {
    fn default() -> Self {
        Self::new(Limits::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use glitch_core::{OrderType, Trade};
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn order(symbol: &str, side: Side, qty: Decimal, price: Decimal) -> Order {
        Order {
            id: "o1".into(),
            symbol: symbol.into(),
            side,
            order_type: OrderType::Limit,
            quantity: qty,
            price: Some(price),
            timestamp: Utc::now(),
        }
    }

    fn fill(symbol: &str, side: Side, qty: Decimal, price: Decimal) -> Trade {
        Trade {
            id: "t1".into(),
            order_id: "o1".into(),
            symbol: symbol.into(),
            side,
            quantity: qty,
            price,
            fee: Decimal::ZERO,
            timestamp: Utc::now(),
        }
    }

    #[test]
    fn allows_order_within_limits() {
        let checker = LimitChecker::default();
        let monitor = crate::monitors::PositionMonitor::new();
        // 0.001 BTC @ $40,000 = $40 < $50 limit
        let o = order("BTC/USD", Side::Buy, d("0.001"), Decimal::from(40000u32));
        assert!(checker.check(&o, &monitor).is_ok());
    }

    #[test]
    fn rejects_position_size_exceeded() {
        let checker = LimitChecker::default();
        let monitor = crate::monitors::PositionMonitor::new();
        // 0.002 BTC @ $40,000 = $80 > $50 limit
        let o = order("BTC/USD", Side::Buy, d("0.002"), Decimal::from(40000u32));
        assert!(matches!(
            checker.check(&o, &monitor),
            Err(RiskViolation::PositionSizeExceeded { .. })
        ));
    }

    #[test]
    fn rejects_open_position_limit() {
        let checker = LimitChecker::default();
        let mut monitor = crate::monitors::PositionMonitor::new();
        // Open 5 small positions.
        for sym in ["A/USD", "B/USD", "C/USD", "D/USD", "E/USD"] {
            monitor.record_fill(&fill(sym, Side::Buy, d("0.001"), Decimal::from(1000u32)));
        }
        let o = order("F/USD", Side::Buy, d("0.001"), Decimal::from(1000u32));
        assert!(matches!(
            checker.check(&o, &monitor),
            Err(RiskViolation::OpenPositionLimitExceeded { .. })
        ));
    }

    #[test]
    fn rejects_daily_loss_limit() {
        let checker = LimitChecker::default();
        let mut monitor = crate::monitors::PositionMonitor::new();
        // Buy 0.004 BTC @ $40,000 = $160 cost, sell @ $0 = $160 loss.
        monitor.record_fill(&fill(
            "BTC/USD",
            Side::Buy,
            d("0.004"),
            Decimal::from(40000u32),
        ));
        monitor.record_fill(&fill("BTC/USD", Side::Sell, d("0.004"), Decimal::ZERO));
        let o = order("ETH/USD", Side::Buy, d("0.01"), Decimal::from(2000u32));
        assert!(matches!(
            checker.check(&o, &monitor),
            Err(RiskViolation::DailyLossLimitExceeded { .. })
        ));
    }
}
