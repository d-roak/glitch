use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StrategyStatus {
    Draft,
    Backtesting,
    Live,
    Stopped,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Strategy {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub status: StrategyStatus,
    /// Serialized strategy graph (see `docs/architecture/strategy-graph.md`).
    #[schema(value_type = Object)]
    pub graph: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateStrategy {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Serialized strategy graph (see `docs/architecture/strategy-graph.md`).
    #[schema(value_type = Object)]
    pub graph: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VenueKind {
    Binance,
    Polymarket,
    Uniswap,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Venue {
    pub id: Uuid,
    pub kind: VenueKind,
    pub label: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Position {
    pub asset: String,
    pub venue: VenueKind,
    #[schema(value_type = String)]
    pub size: Decimal,
    #[schema(value_type = String)]
    pub notional_usd: Decimal,
    #[schema(value_type = String)]
    pub avg_entry_usd: Decimal,
    #[schema(value_type = String)]
    pub mark_usd: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Portfolio {
    pub as_of: DateTime<Utc>,
    #[schema(value_type = String)]
    pub equity_usd: Decimal,
    #[schema(value_type = String)]
    pub cash_usd: Decimal,
    #[schema(value_type = String)]
    pub unrealized_pnl_usd: Decimal,
    pub positions: Vec<Position>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Health {
    pub status: &'static str,
    pub version: &'static str,
}
