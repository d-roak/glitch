use glitch_canon::DecimalString;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractRecord {
    pub condition_id: String,
    pub up_token: String,
    pub down_token: String,
    pub asset: Asset,
    pub interval_seconds: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub strike: DecimalString,
    pub strike_source: StrikeSource,
    pub oracle: String,
    pub twap_seconds: u64,
    pub up_inclusive: bool,
    pub tick_size: DecimalString,
    pub min_shares: DecimalString,
    pub fee_rate: DecimalString,
    pub fee_exponent: u8,
    pub rule_hash: String,
    pub regime: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Asset {
    #[serde(rename = "BTC")]
    Btc,
    #[serde(rename = "ETH")]
    Eth,
    #[serde(rename = "SOL")]
    Sol,
}

impl Asset {
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Btc => "BTC",
            Self::Eth => "ETH",
            Self::Sol => "SOL",
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrikeSource {
    Authoritative,
    Unavailable,
    Proxy,
}

/// Explicit null is allowed for missing receipts or redemptions.
#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OptionalTime(pub Option<u64>);

impl OptionalTime {
    fn decode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::deserialize(deserializer)
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelRecord {
    pub price: DecimalString,
    pub size: DecimalString,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Sequence {
    Sequence { value: u64 },
    Unavailable,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BookRecord {
    Snapshot {
        token: String,
        source_ms: u64,
        #[serde(deserialize_with = "OptionalTime::decode")]
        received_ms: OptionalTime,
        sequence: Sequence,
        bids: Vec<LevelRecord>,
        asks: Vec<LevelRecord>,
    },
    Gap {
        token: String,
        source_ms: u64,
        #[serde(deserialize_with = "OptionalTime::decode")]
        received_ms: OptionalTime,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakerSide {
    Buy,
    Sell,
}

impl TakerSide {
    pub(super) fn opposite(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    Direct,
    Mint,
    Merge,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FillRecord {
    pub tx_hash: String,
    pub log_index: u64,
    pub block_ms: u64,
    pub token: String,
    pub price: DecimalString,
    pub size: DecimalString,
    pub taker_side: TakerSide,
    pub maker: String,
    pub taker: String,
    pub match_kind: MatchKind,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeSide {
    Up,
    Down,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeRecord {
    pub condition_id: String,
    pub side: OutcomeSide,
    pub resolution_ms: u64,
    #[serde(deserialize_with = "OptionalTime::decode")]
    pub redemption_ms: OptionalTime,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwapRecord {
    pub asset: Asset,
    pub source_ms: u64,
    /// Positive integer coefficient at scale 18, encoded as a string.
    pub value_e18: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Records {
    pub contracts: Vec<ContractRecord>,
    pub books: Vec<BookRecord>,
    pub fills: Vec<FillRecord>,
    pub outcomes: Vec<OutcomeRecord>,
    pub twap: Vec<TwapRecord>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Window {
    pub(crate) fn contains(self, timestamp_ms: u64) -> bool {
        (self.start_ms..self.end_ms).contains(&timestamp_ms)
    }

    pub(crate) fn covers(self, other: Self) -> bool {
        self.start_ms <= other.start_ms
            && other.start_ms < other.end_ms
            && other.end_ms <= self.end_ms
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TwapCoverage {
    PreTwap,
    Unavailable,
    Prospective,
}

#[derive(Debug, Serialize, Deserialize, Clone, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RegimeTag {
    Unavailable,
    Documented(Box<DocumentedRegime>),
}

#[derive(Debug, Serialize, Deserialize, Clone, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DocumentedRegime {
    pub maker_fee_rate: DecimalString,
    pub fee_rate: DecimalString,
    pub fee_exponent: u8,
    pub rebate_schedule_id: String,
    pub settlement_rule: String,
    pub up_inclusive: bool,
    pub taker_delay_ms: u64,
    pub exchange_generation: String,
    pub effective_from_ms: u64,
    pub source_urls: Vec<String>,
    pub retrieved_on: String,
    pub evidence: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RegimeCoverage {
    pub id: String,
    pub window: Window,
    pub twap: TwapCoverage,
    pub tag: RegimeTag,
}

#[derive(Debug, Serialize, Deserialize, Clone, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BookResolution {
    Event,
    Coarse,
    Unavailable,
}

#[derive(Debug, Serialize, Deserialize, Clone, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum KnownGaps {
    Documented { windows: Vec<Window> },
    Unavailable,
}

#[derive(Debug, Serialize, Deserialize, Clone, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub schema_version: u32,
    pub source_url: String,
    pub licence: String,
    pub retrieved_on: String,
    pub byte_count: u64,
    pub sha256: String,
    pub coverage: Window,
    pub regimes: Vec<RegimeCoverage>,
    pub book_resolution: BookResolution,
    pub known_gaps: KnownGaps,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Covariate {
    Regime,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolingDeclaration {
    pub regimes: Vec<String>,
    pub covariates: Vec<Covariate>,
}
