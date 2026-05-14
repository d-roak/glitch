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

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WaitlistSubmission {
    pub email: String,
    /// Free-form tag (e.g. `"landing"`) forwarded to getwaitlist.com as
    /// metadata so we can attribute signups later.
    #[serde(default)]
    pub source: Option<String>,
    /// Full referral URL the visitor arrived on (e.g.
    /// `https://glitch.trading?ref_id=ABC`). Forwarded to getwaitlist.com
    /// so the referrer's `amount_referred` is incremented.
    #[serde(default)]
    pub referral_link: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WaitlistAck {
    pub status: &'static str,
    /// Position in the queue, when getwaitlist.com returns one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u64>,
    /// Referral link issued by getwaitlist.com, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referral_link: Option<String>,
    /// How many people the user has already referred — non-zero if the
    /// email was already on the list. The webapp shows this in their
    /// row on the leaderboard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_referred: Option<u64>,
    /// True when the signup was already verified upstream (re-submission
    /// of an already-confirmed email). Lets the webapp jump straight to
    /// the "you're on the list" panel instead of nagging for verification.
    pub verified: bool,
}

/// Returned by `GET /v1/waitlist/verify?uuid=…`, called when the user
/// lands on the site via the verification link in their email. The
/// upstream signup lookup doesn't return the email (PII), so we surface
/// just the bookkeeping needed to render the personalized panel.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WaitlistVerification {
    /// True once the upstream marks the signup `verified=true`. When
    /// false, the email link click hasn't been processed yet (rare).
    pub verified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referral_link: Option<String>,
    pub amount_referred: u64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WaitlistLeaderboardEntry {
    /// Position on the waitlist as reported by getwaitlist.com.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u64>,
    /// Email as reported by the upstream — usually masked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    pub amount_referred: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referral_link: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WaitlistLeaderboard {
    /// `"active"` when getwaitlist.com returns rows; `"inactive"` when
    /// the waitlist owner hasn't enabled the leaderboard feature in
    /// their dashboard. The webapp renders a placeholder in that case.
    pub status: &'static str,
    pub entries: Vec<WaitlistLeaderboardEntry>,
}
