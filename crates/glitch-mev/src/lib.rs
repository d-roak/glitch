//! Offline gas calibration, unsigned transaction pricing and bid research.
//! Callers supply block-scoped rules and target-chain evidence.

pub mod access_list;
pub mod bid;
pub mod deadline;
pub mod placement;

use std::collections::BTreeMap;

use glitch_chain::ChainCatalog;
use serde::{Deserialize, Serialize};

mod ledger;

pub use ledger::{EvaluationRecord, GasLedger, LedgerError, ObservationRecord};
use num_bigint::BigUint;

const QUANTILE_DENOMINATOR: usize = 1_000;
const MAX_CALL_DEPTH: u16 = 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Reject {
    #[error("No profile covers the chain and target block")]
    UnknownProfile,
    #[error("The candidate profile digest differs from the target profile")]
    ProfileMismatch,
    #[error("The profile has no supported envelope for this call")]
    UnsupportedEnvelope,
    #[error("No gas model matches the candidate")]
    NoGasModel,
    #[error("Trace capture requires at least 1,000 nonzero samples")]
    InvalidTraceCapture,
    #[error("Call depth exceeds the EVM frame limit")]
    InvalidCallDepth,
    #[error("Modeled gas exceeds the profile transaction limit")]
    OverTxGasLimit,
    #[error("Fee input does not match the profile")]
    InvalidFeeRules,
    #[error("The fee cap is below the required base fee")]
    FeeCapBelowProjectedBase,
    #[error("Gas or price metering disagrees with the quote")]
    InvalidMetering,
    #[error("Gas or wei arithmetic exceeds the supported width")]
    Overflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum GasBilling {
    Used,
    Limit,
}

pub fn tx_cost(
    billing: GasBilling,
    gas_limit: u64,
    billed_used: u64,
    price: u128,
) -> Result<u128, Reject> {
    let gas = match billing {
        GasBilling::Used => billed_used,
        GasBilling::Limit => gas_limit,
    };
    price.checked_mul(gas.into()).ok_or(Reject::Overflow)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PathShape {
    pub ticks_crossed: u32,
    pub bitmap_words_read: u32,
    pub resting_orders_matched: u32,
    pub hops: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Warmth {
    Cold,
    Preheated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ModelKey {
    pub chain_id: u64,
    pub profile_hash: [u8; 32],
    pub venue: [u8; 20],
    /// Digest covering the code of the path, including any wrappers.
    pub code_hash: [u8; 32],
    pub shape: PathShape,
    pub warmth: Warmth,
}

#[derive(Debug, Default)]
pub struct GasTable(BTreeMap<ModelKey, u64>);

impl GasTable {
    /// Build a nearest-rank p99.9 entry from a complete, homogeneous capture.
    /// Each sample is inner-frame gas from a successful simulation or transaction.
    /// Rebuild with the combined capture when adding samples to an existing key.
    pub fn insert_capture(&mut self, key: ModelKey, inner_frames: &[u64]) -> Result<(), Reject> {
        if inner_frames.len() < QUANTILE_DENOMINATOR || inner_frames.contains(&0) {
            return Err(Reject::InvalidTraceCapture);
        }
        let mut frames = inner_frames.to_vec();
        let rank = frames.len() - frames.len() / QUANTILE_DENOMINATOR;
        let (_, selected, _) = frames.select_nth_unstable(rank - 1);
        let _previous = self.0.insert(key, *selected);
        Ok(())
    }
}

/// Compute ceil(inner * (64/63)^depth) with one final rounding.
pub fn forwarded_gas(inner: u64, depth: u16) -> Result<u64, Reject> {
    if depth > MAX_CALL_DEPTH {
        return Err(Reject::InvalidCallDepth);
    }
    let numerator = BigUint::from(inner) << (6 * u32::from(depth));
    let denominator = BigUint::from(63u8).pow(depth.into());
    let rounded = (numerator + &denominator - 1u8) / denominator;
    u64::try_from(rounded).map_err(|_| Reject::Overflow)
}

#[derive(Debug, Clone, Copy)]
pub struct CallIntrinsic {
    pub transaction: u64,
    pub zero_byte: u64,
    pub nonzero_byte: u64,
}

struct IntrinsicGas {
    call: CallIntrinsic,
    access_address: u64,
    access_key: u64,
}

impl IntrinsicGas {
    fn for_call(&self, calldata: &[u8], access_list_storage_keys: &[u32]) -> Result<u64, Reject> {
        let with_data = calldata
            .iter()
            .try_fold(self.call.transaction, |total, byte| {
                let cost = if *byte == 0 {
                    self.call.zero_byte
                } else {
                    self.call.nonzero_byte
                };
                total.checked_add(cost).ok_or(Reject::Overflow)
            })?;
        access_list_storage_keys
            .iter()
            .try_fold(with_data, |total, keys| {
                self.access_key
                    .checked_mul(u64::from(*keys))
                    .and_then(|keys| keys.checked_add(self.access_address))
                    .and_then(|address| total.checked_add(address))
                    .ok_or(Reject::Overflow)
            })
    }
}

struct GasRules {
    billing: GasBilling,
    tx_gas_limit: u64,
    intrinsic: IntrinsicGas,
    fee_market: FeeMarket,
    priority_ordering: bool,
}

enum FeeMarket {
    Type2 { change_denominator: u64 },
    Legacy,
    Fixed { gas_price: u128 },
}

#[derive(Debug, Clone, Copy)]
pub enum Fees {
    Type2 {
        base: u128,
        blocks_ahead: u16,
        tip: u128,
        fee_cap: u128,
    },
    Legacy {
        gas_price: u128,
    },
    Fixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Pricing {
    Type2 { max_fee: u128, tip: u128 },
    Legacy { gas_price: u128 },
}

impl Pricing {
    pub fn price_per_gas(self, base: u128) -> Result<u128, Reject> {
        match self {
            Self::Legacy { gas_price } => Ok(gas_price),
            Self::Type2 { max_fee, tip } => {
                let headroom = max_fee
                    .checked_sub(base)
                    .ok_or(Reject::FeeCapBelowProjectedBase)?;
                Ok(base + tip.min(headroom))
            }
        }
    }

    fn accepts_receipt_price(self, price: u128) -> bool {
        match self {
            Self::Legacy { gas_price } => price == gas_price,
            Self::Type2 { max_fee, .. } => price <= max_fee,
        }
    }
}

impl Fees {
    fn pricing(self, market: &FeeMarket) -> Result<Pricing, Reject> {
        match (self, market) {
            (Self::Legacy { gas_price }, FeeMarket::Legacy) => Ok(Pricing::Legacy { gas_price }),
            (Self::Fixed, FeeMarket::Fixed { gas_price }) => Ok(Pricing::Legacy {
                gas_price: *gas_price,
            }),
            (
                Self::Type2 {
                    base,
                    blocks_ahead,
                    tip,
                    fee_cap,
                },
                FeeMarket::Type2 { change_denominator },
            ) => {
                if *change_denominator == 0 {
                    return Err(Reject::InvalidFeeRules);
                }
                let mut projected = base;
                for _ in 0..=blocks_ahead {
                    let step = (projected / u128::from(*change_denominator)).max(1);
                    projected = projected.checked_add(step).ok_or(Reject::Overflow)?;
                }
                let available_tip = fee_cap
                    .checked_sub(projected)
                    .ok_or(Reject::FeeCapBelowProjectedBase)?;
                let tip = tip.min(available_tip);
                Ok(Pricing::Type2 {
                    max_fee: projected + tip,
                    tip,
                })
            }
            _ => Err(Reject::InvalidFeeRules),
        }
    }
}

pub struct Candidate<'a> {
    pub key: ModelKey,
    pub call_depth: u16,
    pub calldata: &'a [u8],
    /// One entry per access-list address, containing its encoded key count.
    pub access_list_storage_keys: &'a [u32],
    /// Profit before transaction fees, in native wei.
    pub simulated_profit: i128,
    /// Expected charged gas after refunds for used-gas billing.
    pub simulated_billed_gas: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Quote {
    pub gas_limit: u64,
    pub pricing: Pricing,
    /// Cost at the projected base fee or explicit legacy price.
    pub estimated_cost: u128,
    pub priority_cost: Option<u128>,
    /// Native wei per unit of signed gas, truncated toward zero.
    pub profit_per_gas: i128,
    billing: GasBilling,
}

/// Retain this row for every evaluated candidate, including rejected quotes.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Evaluation {
    pub key: ModelKey,
    pub target_block: u64,
    pub simulated_profit: i128,
    pub quote: Result<Quote, Reject>,
}

pub fn evaluate(
    candidate: &Candidate<'_>,
    catalog: &ChainCatalog,
    target_block: u64,
    call_intrinsic: CallIntrinsic,
    fees: Fees,
    table: &GasTable,
) -> Evaluation {
    Evaluation {
        key: candidate.key,
        target_block,
        simulated_profit: candidate.simulated_profit,
        quote: profile_rules(candidate, catalog, target_block, call_intrinsic)
            .and_then(|rules| quote(candidate, &rules, fees, table)),
    }
}

fn profile_rules(
    candidate: &Candidate<'_>,
    catalog: &ChainCatalog,
    target_block: u64,
    call: CallIntrinsic,
) -> Result<GasRules, Reject> {
    let profile = catalog
        .at(candidate.key.chain_id, target_block)
        .map_err(|_| Reject::UnknownProfile)?;
    let mut profile_hash = [0; 32];
    hex::decode_to_slice(profile.hash().as_str(), &mut profile_hash)
        .map_err(|_| Reject::ProfileMismatch)?;
    if profile_hash != candidate.key.profile_hash {
        return Err(Reject::ProfileMismatch);
    }
    let rules = profile.rules();
    let fee_market = match rules.fee_market {
        glitch_chain::FeeMarket::BaseFee {
            change_denominator, ..
        } if rules.tx_types.contains(&2) => FeeMarket::Type2 { change_denominator },
        glitch_chain::FeeMarket::Legacy {} if rules.tx_types.contains(&0) => FeeMarket::Legacy,
        glitch_chain::FeeMarket::Fixed { wei_per_gas } if rules.tx_types.contains(&0) => {
            FeeMarket::Fixed {
                gas_price: wei_per_gas.0,
            }
        }
        _ => return Err(Reject::UnsupportedEnvelope),
    };
    if !matches!(fee_market, FeeMarket::Type2 { .. })
        && !candidate.access_list_storage_keys.is_empty()
    {
        return Err(Reject::UnsupportedEnvelope);
    }
    let billing = match rules.gas_billing {
        glitch_chain::GasBilling::Limit {} => GasBilling::Limit,
        glitch_chain::GasBilling::Used { .. } => GasBilling::Used,
    };
    Ok(GasRules {
        billing,
        tx_gas_limit: rules.limits.tx_gas,
        intrinsic: IntrinsicGas {
            call,
            access_address: u64::from(rules.gas_schedule.access_list_address),
            access_key: u64::from(rules.gas_schedule.access_list_key),
        },
        fee_market,
        priority_ordering: rules
            .ordering
            .iter()
            .any(|ordering| matches!(ordering, glitch_chain::Ordering::PriorityFee {})),
    })
}

fn quote(
    candidate: &Candidate<'_>,
    rules: &GasRules,
    fees: Fees,
    table: &GasTable,
) -> Result<Quote, Reject> {
    let inner = *table.0.get(&candidate.key).ok_or(Reject::NoGasModel)?;
    if rules.intrinsic.call.transaction == 0 {
        return Err(Reject::InvalidMetering);
    }
    let intrinsic = rules
        .intrinsic
        .for_call(candidate.calldata, candidate.access_list_storage_keys)?;
    let gas_limit = forwarded_gas(inner, candidate.call_depth)?
        .checked_add(intrinsic)
        .ok_or(Reject::Overflow)?;
    if gas_limit > rules.tx_gas_limit {
        return Err(Reject::OverTxGasLimit);
    }
    if rules.billing == GasBilling::Used && candidate.simulated_billed_gas > gas_limit {
        return Err(Reject::InvalidMetering);
    }
    let pricing = fees.pricing(&rules.fee_market)?;
    let (price, priority_cost) = match pricing {
        Pricing::Type2 { max_fee, tip } => (
            max_fee,
            rules
                .priority_ordering
                .then(|| tx_cost(GasBilling::Limit, gas_limit, 0, tip))
                .transpose()?,
        ),
        Pricing::Legacy { gas_price } => (gas_price, None),
    };
    Ok(Quote {
        gas_limit,
        pricing,
        estimated_cost: tx_cost(
            rules.billing,
            gas_limit,
            candidate.simulated_billed_gas,
            price,
        )?,
        priority_cost,
        profit_per_gas: candidate.simulated_profit / i128::from(gas_limit),
        billing: rules.billing,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum GasObservation {
    Landed {
        receipt_gas_used: u64,
        effective_price: u128,
    },
    Simulated {
        billed_gas: u64,
        base_fee: u128,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ShadowGas {
    pub gas_limit: u64,
    pub receipt_gas_used: Option<u64>,
    /// Whole-transaction trace metering, including intrinsic gas before refunds.
    pub traced_gas: u64,
    pub billed_gas: u64,
    /// Negative when an uncapped simulation needs more gas than the chosen limit.
    pub traced_headroom: i128,
    pub billed_unused_gas: u64,
    pub cost: u128,
}

impl Quote {
    pub fn observe(
        self,
        observation: GasObservation,
        traced_gas: u64,
    ) -> Result<ShadowGas, Reject> {
        let (receipt_gas_used, metered_gas, price) = match observation {
            GasObservation::Landed {
                receipt_gas_used,
                effective_price,
            } => {
                if !self.pricing.accepts_receipt_price(effective_price)
                    || traced_gas > self.gas_limit
                    || (self.billing == GasBilling::Limit && receipt_gas_used != self.gas_limit)
                {
                    return Err(Reject::InvalidMetering);
                }
                (Some(receipt_gas_used), receipt_gas_used, effective_price)
            }
            GasObservation::Simulated {
                billed_gas,
                base_fee,
            } => (None, billed_gas, self.pricing.price_per_gas(base_fee)?),
        };
        let billed_gas = match self.billing {
            GasBilling::Used if metered_gas <= traced_gas => metered_gas,
            GasBilling::Used => return Err(Reject::InvalidMetering),
            GasBilling::Limit => self.gas_limit,
        };
        Ok(ShadowGas {
            gas_limit: self.gas_limit,
            receipt_gas_used,
            traced_gas,
            billed_gas,
            traced_headroom: i128::from(self.gas_limit) - i128::from(traced_gas),
            billed_unused_gas: billed_gas.saturating_sub(traced_gas),
            cost: tx_cost(self.billing, self.gas_limit, billed_gas, price)?,
        })
    }
}
