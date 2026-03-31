use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Utc;
use rust_decimal::Decimal;
use thiserror::Error;

use glitch_core::{Order, OrderType, Side};

use crate::monitors::PositionMonitor;

/// Configuration for circuit-breaker thresholds.
///
/// Load from environment variables via [`CircuitBreakerConfig::from_env`]:
/// - `RISK_CB_DRAWDOWN_PCT`      — daily loss / bankroll % to trip on (default 10.0)
/// - `RISK_CB_CONCENTRATION_PCT` — single position / bankroll % to trip on (default 50.0)
/// - `RISK_CB_BANKROLL_USD`      — total bankroll in USD (default 1000.0)
#[derive(Debug, Clone)]
pub struct CircuitBreakerConfig {
    /// Daily drawdown threshold as a percentage (0–100). Default: 10.
    pub drawdown_pct: Decimal,
    /// Single-position concentration threshold as a percentage (0–100). Default: 50.
    pub concentration_pct: Decimal,
    /// Total bankroll in USD used to compute drawdown and concentration ratios.
    pub bankroll_usd: Decimal,
}

impl CircuitBreakerConfig {
    /// Build config from environment variables, falling back to defaults.
    pub fn from_env() -> Self {
        fn env_decimal(key: &str, default: u32) -> Decimal {
            std::env::var(key)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(|| Decimal::from(default))
        }
        Self {
            drawdown_pct: env_decimal("RISK_CB_DRAWDOWN_PCT", 10),
            concentration_pct: env_decimal("RISK_CB_CONCENTRATION_PCT", 50),
            bankroll_usd: env_decimal("RISK_CB_BANKROLL_USD", 1000),
        }
    }
}

impl Default for CircuitBreakerConfig {
    fn default() -> Self {
        Self {
            drawdown_pct: Decimal::from(10u32),
            concentration_pct: Decimal::from(50u32),
            bankroll_usd: Decimal::from(1000u32),
        }
    }
}

/// Reason a circuit breaker was tripped.
#[derive(Debug, Clone, Error)]
pub enum BreakerTrip {
    #[error(
        "daily drawdown {drawdown_pct:.1}% >= threshold {threshold_pct:.1}% \
         (loss ${loss:.2} / bankroll ${bankroll:.2})"
    )]
    DrawdownExceeded {
        drawdown_pct: Decimal,
        threshold_pct: Decimal,
        loss: Decimal,
        bankroll: Decimal,
    },
    #[error(
        "position concentration {concentration_pct:.1}% >= threshold {threshold_pct:.1}% \
         for {symbol} (value ${value:.2} / bankroll ${bankroll:.2})"
    )]
    ConcentrationExceeded {
        symbol: String,
        concentration_pct: Decimal,
        threshold_pct: Decimal,
        value: Decimal,
        bankroll: Decimal,
    },
}

/// Circuit breaker — trips when a portfolio threshold is breached and blocks
/// all new orders until explicitly reset by an operator.
///
/// Call [`CircuitBreaker::evaluate`] after every fill (or pre-order) to detect
/// breaches. Once tripped, [`CircuitBreaker::is_tripped`] returns `true` and
/// callers must block order submission. Reset only after human review via
/// [`CircuitBreaker::reset`].
pub struct CircuitBreaker {
    config: CircuitBreakerConfig,
    tripped: AtomicBool,
}

impl CircuitBreaker {
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            config,
            tripped: AtomicBool::new(false),
        }
    }

    /// Returns `true` if the breaker has been tripped (even if current
    /// conditions have since recovered — reset requires a manual call).
    pub fn is_tripped(&self) -> bool {
        self.tripped.load(Ordering::SeqCst)
    }

    /// Evaluate current portfolio state against thresholds.
    ///
    /// If a threshold is crossed, sets the tripped flag, emits a CRITICAL
    /// `tracing::error!` event, and returns the [`BreakerTrip`] reason.
    /// Returns `None` when all thresholds are clear. Already-tripped state
    /// is not re-evaluated — use [`is_tripped`] to check persistent state.
    pub fn evaluate(&self, monitor: &PositionMonitor) -> Option<BreakerTrip> {
        if self.tripped.load(Ordering::SeqCst) {
            return None;
        }

        // 1. Daily drawdown check.
        let daily_pnl = monitor.daily_pnl();
        if daily_pnl < Decimal::ZERO && self.config.bankroll_usd > Decimal::ZERO {
            let loss = -daily_pnl;
            let drawdown_pct =
                (loss / self.config.bankroll_usd) * Decimal::from(100u32);
            if drawdown_pct >= self.config.drawdown_pct {
                self.tripped.store(true, Ordering::SeqCst);
                let trip = BreakerTrip::DrawdownExceeded {
                    drawdown_pct,
                    threshold_pct: self.config.drawdown_pct,
                    loss,
                    bankroll: self.config.bankroll_usd,
                };
                tracing::error!(reason = %trip, "CIRCUIT BREAKER TRIPPED");
                return Some(trip);
            }
        }

        // 2. Position concentration check.
        if self.config.bankroll_usd > Decimal::ZERO {
            for pos in monitor.positions().values() {
                if pos.net_qty == Decimal::ZERO {
                    continue;
                }
                let value = pos.net_qty.abs() * pos.avg_cost;
                let concentration_pct =
                    (value / self.config.bankroll_usd) * Decimal::from(100u32);
                if concentration_pct >= self.config.concentration_pct {
                    self.tripped.store(true, Ordering::SeqCst);
                    let trip = BreakerTrip::ConcentrationExceeded {
                        symbol: pos.symbol.clone(),
                        concentration_pct,
                        threshold_pct: self.config.concentration_pct,
                        value,
                        bankroll: self.config.bankroll_usd,
                    };
                    tracing::error!(reason = %trip, "CIRCUIT BREAKER TRIPPED");
                    return Some(trip);
                }
            }
        }

        None
    }

    /// Generate opposing GTC limit orders to flatten all open positions.
    ///
    /// Prices are set to each position's average cost basis. Callers should
    /// cancel all open orders before submitting these, and use a `dry_run`
    /// flag at the call site to log without actually submitting.
    pub fn emergency_close_orders(&self, monitor: &PositionMonitor) -> Vec<Order> {
        monitor
            .positions()
            .values()
            .filter(|p| p.net_qty != Decimal::ZERO)
            .map(|p| {
                let (side, qty) = if p.net_qty > Decimal::ZERO {
                    (Side::Sell, p.net_qty)
                } else {
                    (Side::Buy, p.net_qty.abs())
                };
                Order {
                    id: format!(
                        "emergency-close-{}:{}",
                        p.symbol,
                        Utc::now().timestamp_millis()
                    ),
                    symbol: p.symbol.clone(),
                    side,
                    order_type: OrderType::Limit,
                    quantity: qty,
                    price: Some(p.avg_cost),
                    timestamp: Utc::now(),
                }
            })
            .collect()
    }

    /// Reset the circuit breaker. **Only call after explicit human review.**
    pub fn reset(&self) {
        self.tripped.store(false, Ordering::SeqCst);
        tracing::warn!("circuit breaker reset by operator");
    }
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self::new(CircuitBreakerConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use glitch_core::Trade;

    fn make_trade(symbol: &str, side: Side, qty: Decimal, price: Decimal) -> Trade {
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

    fn default_config() -> CircuitBreakerConfig {
        CircuitBreakerConfig {
            drawdown_pct: Decimal::from(10u32),
            concentration_pct: Decimal::from(50u32),
            bankroll_usd: Decimal::from(1000u32),
        }
    }

    #[test]
    fn no_trip_below_thresholds() {
        let cb = CircuitBreaker::new(default_config());
        let mut monitor = crate::monitors::PositionMonitor::new();
        // $40 position in $1000 bankroll = 4% concentration (below 50%)
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Buy,
            Decimal::from(100u32),
            Decimal::new(4, 1), // $0.40
        ));
        assert!(cb.evaluate(&monitor).is_none());
        assert!(!cb.is_tripped());
    }

    #[test]
    fn trips_on_drawdown() {
        let cb = CircuitBreaker::new(default_config());
        let mut monitor = crate::monitors::PositionMonitor::new();
        // Buy 1000 tokens @ $0.20 = $200 cost; sell @ $0.09 = $90 proceeds → $110 loss (11%)
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Buy,
            Decimal::from(1000u32),
            Decimal::new(20, 2),
        ));
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Sell,
            Decimal::from(1000u32),
            Decimal::new(9, 2),
        ));
        assert!(matches!(
            cb.evaluate(&monitor),
            Some(BreakerTrip::DrawdownExceeded { .. })
        ));
        assert!(cb.is_tripped());
    }

    #[test]
    fn trips_on_concentration() {
        let cb = CircuitBreaker::new(default_config());
        let mut monitor = crate::monitors::PositionMonitor::new();
        // Buy 1000 tokens @ $0.60 = $600 = 60% of $1000 bankroll (above 50%)
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Buy,
            Decimal::from(1000u32),
            Decimal::new(60, 2),
        ));
        assert!(matches!(
            cb.evaluate(&monitor),
            Some(BreakerTrip::ConcentrationExceeded { .. })
        ));
        assert!(cb.is_tripped());
    }

    #[test]
    fn no_reevaluate_when_already_tripped() {
        let cb = CircuitBreaker::new(default_config());
        let mut monitor = crate::monitors::PositionMonitor::new();
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Buy,
            Decimal::from(1000u32),
            Decimal::new(60, 2),
        ));
        cb.evaluate(&monitor); // trips
        assert!(cb.is_tripped());
        // Second evaluate returns None (already tripped, no re-evaluation)
        assert!(cb.evaluate(&monitor).is_none());
    }

    #[test]
    fn emergency_close_generates_opposing_sell() {
        let cb = CircuitBreaker::new(default_config());
        let mut monitor = crate::monitors::PositionMonitor::new();
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Buy,
            Decimal::from(100u32),
            Decimal::new(50, 2), // $0.50
        ));
        let orders = cb.emergency_close_orders(&monitor);
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].symbol, "TOK1");
        assert_eq!(orders[0].side, Side::Sell);
        assert_eq!(orders[0].quantity, Decimal::from(100u32));
        assert_eq!(orders[0].price, Some(Decimal::new(50, 2)));
        assert!(matches!(orders[0].order_type, OrderType::Limit));
    }

    #[test]
    fn emergency_close_generates_opposing_buy_for_short() {
        let cb = CircuitBreaker::new(default_config());
        let mut monitor = crate::monitors::PositionMonitor::new();
        // Simulate a short: buy then sell more than bought
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Buy,
            Decimal::from(50u32),
            Decimal::new(50, 2),
        ));
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Sell,
            Decimal::from(150u32),
            Decimal::new(50, 2),
        ));
        // net_qty = 50 - 150 = -100 (short)
        let orders = cb.emergency_close_orders(&monitor);
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].side, Side::Buy);
        assert_eq!(orders[0].quantity, Decimal::from(100u32));
    }

    #[test]
    fn reset_clears_tripped_state() {
        let cb = CircuitBreaker::new(default_config());
        let mut monitor = crate::monitors::PositionMonitor::new();
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Buy,
            Decimal::from(1000u32),
            Decimal::new(20, 2),
        ));
        monitor.record_fill(&make_trade(
            "TOK1",
            Side::Sell,
            Decimal::from(1000u32),
            Decimal::new(9, 2),
        ));
        cb.evaluate(&monitor);
        assert!(cb.is_tripped());
        cb.reset();
        assert!(!cb.is_tripped());
    }
}
