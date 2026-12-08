//! Offline paired quote inputs and capture provenance.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VerifiedArchive {
    pub declaration_sha256: String,
    pub summary_sha256: String,
    pub records: u64,
    pub raw_bytes: u64,
    pub trade_events: u64,
    pub complete: bool,
    pub continuous_connection: bool,
    pub live_eligible: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub enum Follower {
    #[serde(rename = "ETH")]
    Eth,
    #[serde(rename = "SOL")]
    Sol,
}

impl Follower {
    pub const fn coin(self) -> &'static str {
        match self {
            Self::Eth => "ETH",
            Self::Sol => "SOL",
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairRequest {
    pub follower: Follower,
    pub start_ms: u64,
    pub end_ms: u64,
    pub max_quote_gap_ms: u64,
    pub max_source_age_ms: u64,
    pub max_clock_divergence_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub receipt_ms: u64,
    pub source_ms: u64,
    /// Exact decimal midpoint, encoded as a string.
    pub midpoint: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairedQuotes {
    pub btc: Vec<Quote>,
    pub follower: Vec<Quote>,
    /// Maximum receipt minus exchange timestamp among accepted quotes.
    pub max_receipt_age_ms: u64,
    /// Maximum elapsed wall/monotonic difference since the connection anchor.
    pub max_clock_divergence_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairReplay {
    pub archive: VerifiedArchive,
    pub request: PairRequest,
    /// Unavailable if either stream lacks coverage or continuity.
    pub quotes: Option<PairedQuotes>,
}
