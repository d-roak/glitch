use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Per-strategy risk envelope, embedded in every strategy-graph document.
///
/// Field semantics follow `docs/architecture/strategy-graph.md`. All fields are
/// optional — a missing field means the limit is not enforced for that
/// strategy (account-wide limits still apply).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiskEnvelope {
    /// Single-position notional cap as a fraction of declared portfolio (0–1].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_notional_pct_portfolio: Option<Decimal>,
    /// Maximum leverage (1 = spot only). Cap: 100x.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_leverage: Option<u32>,
    /// Maximum number of simultaneously open positions for this strategy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrent_positions: Option<usize>,
    /// Sliding-window cap on order submissions in the trailing 60 seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_orders_per_minute: Option<u32>,
    /// Auto-attached stop loss as a fraction of entry price (0–1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_loss_pct: Option<Decimal>,
    /// Auto-attached take profit as a fraction of entry price (0–10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_profit_pct: Option<Decimal>,
    /// Minimum gap between actions firing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_seconds: Option<u64>,
}

/// Bounds checks on individual envelope fields. Distinct from a runtime
/// `RiskViolation`: an `EnvelopeError` means the envelope is malformed.
#[derive(Debug, Clone, Error, Serialize)]
pub enum EnvelopeError {
    #[error("max_notional_pct_portfolio must be in (0, 1], got {0}")]
    NotionalPctOutOfRange(Decimal),
    #[error("max_leverage must be in [1, 100], got {0}")]
    LeverageOutOfRange(u32),
    #[error("max_concurrent_positions must be > 0, got 0")]
    ConcurrentPositionsZero,
    #[error("max_orders_per_minute must be > 0, got 0")]
    OrderRateZero,
    #[error("stop_loss_pct must be in (0, 1], got {0}")]
    StopLossOutOfRange(Decimal),
    #[error("take_profit_pct must be in (0, 10], got {0}")]
    TakeProfitOutOfRange(Decimal),
}

impl RiskEnvelope {
    /// Validate that every set field is within bounds. Unset fields are
    /// always considered valid.
    pub fn validate(&self) -> Result<(), EnvelopeError> {
        if let Some(v) = self.max_notional_pct_portfolio {
            if v <= Decimal::ZERO || v > Decimal::from(1u32) {
                return Err(EnvelopeError::NotionalPctOutOfRange(v));
            }
        }
        if let Some(v) = self.max_leverage {
            if v == 0 || v > 100 {
                return Err(EnvelopeError::LeverageOutOfRange(v));
            }
        }
        if let Some(v) = self.max_concurrent_positions {
            if v == 0 {
                return Err(EnvelopeError::ConcurrentPositionsZero);
            }
        }
        if let Some(v) = self.max_orders_per_minute {
            if v == 0 {
                return Err(EnvelopeError::OrderRateZero);
            }
        }
        if let Some(v) = self.stop_loss_pct {
            if v <= Decimal::ZERO || v > Decimal::from(1u32) {
                return Err(EnvelopeError::StopLossOutOfRange(v));
            }
        }
        if let Some(v) = self.take_profit_pct {
            if v <= Decimal::ZERO || v > Decimal::from(10u32) {
                return Err(EnvelopeError::TakeProfitOutOfRange(v));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn empty_envelope_is_valid() {
        assert!(RiskEnvelope::default().validate().is_ok());
    }

    #[test]
    fn valid_envelope_passes() {
        let env = RiskEnvelope {
            max_notional_pct_portfolio: Some(d("0.05")),
            max_leverage: Some(10),
            max_concurrent_positions: Some(3),
            max_orders_per_minute: Some(30),
            stop_loss_pct: Some(d("0.08")),
            take_profit_pct: Some(d("0.15")),
            cooldown_seconds: Some(60),
        };
        assert!(env.validate().is_ok());
    }

    #[test]
    fn rejects_notional_pct_too_high() {
        let env = RiskEnvelope {
            max_notional_pct_portfolio: Some(d("1.5")),
            ..Default::default()
        };
        assert!(matches!(
            env.validate(),
            Err(EnvelopeError::NotionalPctOutOfRange(_))
        ));
    }

    #[test]
    fn rejects_leverage_too_high() {
        let env = RiskEnvelope {
            max_leverage: Some(200),
            ..Default::default()
        };
        assert!(matches!(
            env.validate(),
            Err(EnvelopeError::LeverageOutOfRange(_))
        ));
    }

    #[test]
    fn rejects_zero_concurrent_positions() {
        let env = RiskEnvelope {
            max_concurrent_positions: Some(0),
            ..Default::default()
        };
        assert!(matches!(
            env.validate(),
            Err(EnvelopeError::ConcurrentPositionsZero)
        ));
    }

    #[test]
    fn rejects_zero_order_rate() {
        let env = RiskEnvelope {
            max_orders_per_minute: Some(0),
            ..Default::default()
        };
        assert!(matches!(env.validate(), Err(EnvelopeError::OrderRateZero)));
    }

    #[test]
    fn round_trip_json() {
        let env = RiskEnvelope {
            max_leverage: Some(10),
            max_notional_pct_portfolio: Some(d("0.05")),
            ..Default::default()
        };
        let json = serde_json::to_string(&env).unwrap();
        let parsed: RiskEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.max_leverage, Some(10));
        assert_eq!(parsed.max_notional_pct_portfolio, Some(d("0.05")));
    }
}
