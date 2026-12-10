use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChainFile {
    pub chain_id: u64,
    pub profiles: Vec<ProfileRules>,
}

/// Rules for one closed block interval. Obtain validated rules from a catalog.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRules {
    pub valid_from_block: u64,
    pub valid_through_block: u64,
    pub timing: Timing,
    pub reorg: Reorg,
    pub gas_billing: GasBilling,
    pub fee_market: FeeMarket,
    pub tx_types: BTreeSet<i64>,
    pub ordering: Vec<Ordering>,
    pub mempool: Mempool,
    pub gas_schedule: GasSchedule,
    pub limits: Limits,
    pub reserve: Reserve,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<Replacement>,
    pub state_lookback: Lookback,
    pub sources: Sources,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Timing {
    pub block_time_ms: u64,
    pub finality_ms: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reorg {
    pub max_depth: u8,
    pub heads: Heads,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Heads {
    Speculative,
    FinalizedOnly,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GasBilling {
    Used { refunds: Refunds },
    Limit {},
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refunds {
    Enabled,
    Disabled,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FeeMarket {
    Legacy {},
    BaseFee {
        change_denominator: u64,
        elasticity: u64,
    },
    Fixed {
        wei_per_gas: Wei,
    },
}

/// Base-10 wei represented as a TOML string and bounded by u128.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Wei(pub u128);

impl TryFrom<String> for Wei {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("wei must be an unsigned decimal string");
        }
        value.parse().map(Self).map_err(|_| "wei exceeds u128")
    }
}

impl From<Wei> for String {
    fn from(value: Wei) -> Self {
        value.0.to_string()
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ordering {
    PriorityFee {},
    BuilderBundle {
        endpoints: Vec<String>,
    },
    OnchainAuction {
        handler: String,
        section: AuctionSection,
    },
    Fcfs {},
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuctionSection {
    BeforePublic,
    AfterPublic,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Mempool {
    PublicGossip {},
    LeaderForwarded { lookahead_leaders: u8 },
    SequencerPrivate {},
    None {},
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GasSchedule {
    pub cold_account: u32,
    pub warm_access: u32,
    pub cold_storage: u32,
    pub sstore_base: u32,
    pub sstore_write: u32,
    pub state_growth: u32,
    pub access_list_address: u32,
    pub access_list_key: u32,
    pub storage_unit: StorageUnit,
}

impl GasSchedule {
    pub fn access_list_saving_account(&self) -> i64 {
        i64::from(self.cold_account)
            - i64::from(self.warm_access)
            - i64::from(self.access_list_address)
    }

    /// The saving for one cold storage unit, as defined by this schedule.
    pub fn access_list_saving_key(&self) -> i64 {
        i64::from(self.cold_storage) - i64::from(self.warm_access) - i64::from(self.access_list_key)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StorageUnit {
    Slot {},
    Page { slots: u16 },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub tx_gas: u64,
    pub block_gas: u64,
    pub runtime_code: u64,
    pub init_code: u64,
    pub memory_cap: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Replacement {
    pub min_bump_bps: u16,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reserve {
    None {},
    MinBalance {
        wei: Wei,
        delegated_eoa: DelegatedEoa,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DelegatedEoa {
    Strict,
    Standard,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Lookback {
    HeadOnly {},
    Recent { blocks: u64 },
    Archive {},
}

pub type Sources = BTreeMap<SourceGroup, Vec<Source>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceGroup {
    Identity,
    Timing,
    Reorg,
    GasBilling,
    FeeMarket,
    TxTypes,
    Ordering,
    Mempool,
    GasSchedule,
    Limits,
    Reserve,
    StateLookback,
}

impl SourceGroup {
    pub(crate) const ALL: [Self; 12] = [
        Self::Identity,
        Self::Timing,
        Self::Reorg,
        Self::GasBilling,
        Self::FeeMarket,
        Self::TxTypes,
        Self::Ordering,
        Self::Mempool,
        Self::GasSchedule,
        Self::Limits,
        Self::Reserve,
        Self::StateLookback,
    ];
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub url: String,
    pub retrieved_at: String,
}
