use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use glitch_core::{Side, Venue};

/// Strategy identifier. A string for now (TUI uses `"tui"`; the strategy engine
/// will supply a Uuid-as-string).
pub type StrategyId = String;

/// How `size` is expressed on an [`OrderIntent`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "unit", rename_all = "snake_case")]
pub enum SizeSpec {
    NotionalUsd { value: Decimal },
    BaseQty { value: Decimal },
    PctPortfolio { value: Decimal },
}

impl SizeSpec {
    /// Project the intent's notional in USD given a reference price for
    /// `BaseQty` and the portfolio equity for `PctPortfolio`.
    pub fn projected_notional_usd(
        &self,
        ref_price_usd: Decimal,
        portfolio_equity_usd: Decimal,
    ) -> Decimal {
        match self {
            SizeSpec::NotionalUsd { value } => *value,
            SizeSpec::BaseQty { value } => value.abs() * ref_price_usd,
            SizeSpec::PctPortfolio { value } => value.abs() * portfolio_equity_usd,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentKind {
    OpenPosition,
    ClosePosition,
    LimitOrder,
    CancelAll,
    SetStop,
    SetTakeProfit,
}

/// Time-in-force semantics.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tif {
    Gtc,
    Gtd,
    Fok,
    Fak,
    Ioc,
}

/// Engine-internal order intent emitted by a strategy. Pre-trade risk
/// translates this into a venue-specific `OrderRequest` only after passing
/// every applicable check.
///
/// Shape follows `docs/architecture/aggregators.md` §"Order path". The
/// `asset` field is the user-facing asset name (`"BTC"`) — when
/// `glitch-aggregator` lands it'll be replaced by an `AssetRef`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderIntent {
    pub strategy_id: StrategyId,
    pub asset: String,
    pub side: Side,
    pub size: SizeSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leverage: Option<u32>,
    pub kind: IntentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue_hint: Option<Venue>,
    /// Limit price for non-market intents. Required for risk checks that
    /// need a notional projection when `size` is `BaseQty`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Decimal>,
    pub time_in_force: Tif,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn projected_notional_notional_usd() {
        let s = SizeSpec::NotionalUsd { value: d("100") };
        assert_eq!(s.projected_notional_usd(d("40000"), d("1000")), d("100"));
    }

    #[test]
    fn projected_notional_base_qty() {
        let s = SizeSpec::BaseQty { value: d("0.001") };
        assert_eq!(s.projected_notional_usd(d("40000"), d("1000")), d("40"));
    }

    #[test]
    fn projected_notional_pct_portfolio() {
        let s = SizeSpec::PctPortfolio { value: d("0.05") };
        assert_eq!(s.projected_notional_usd(d("40000"), d("1000")), d("50"));
    }

    #[test]
    fn intent_round_trip_json() {
        let intent = OrderIntent {
            strategy_id: "s1".into(),
            asset: "BTC".into(),
            side: Side::Buy,
            size: SizeSpec::NotionalUsd { value: d("100") },
            leverage: Some(10),
            kind: IntentKind::OpenPosition,
            venue_hint: Some(Venue::Binance),
            limit: Some(d("40000")),
            time_in_force: Tif::Gtc,
        };
        let json = serde_json::to_string(&intent).unwrap();
        let parsed: OrderIntent = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.asset, "BTC");
        assert_eq!(parsed.leverage, Some(10));
    }
}
