//! Exact share accounting over one condition in a pinned offline archive.

use super::{
    Archive, Error, FillRecord, MatchKind, Result, TakerSide, decimal, prefixed_hex, require,
};
use bigdecimal::BigDecimal;
use glitch_canon::{DecimalString, Strict, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const ENGINE_ID: &str = "pm_fill_ledger_v1";
const SCHEMA_VERSION: u8 = 1;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    schema_version: u8,
    archive_manifest_sha256: String,
    condition_id: String,
    movements: Vec<Movement>,
    prints: Vec<Print>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Movement {
    tx_hash: String,
    log_index: u64,
    block_ms: u64,
    address: String,
    movement: MovementKind,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum MovementKind {
    Split {
        shares: DecimalString,
    },
    Merge {
        shares: DecimalString,
    },
    Redeem {
        up_shares: DecimalString,
        down_shares: DecimalString,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Print {
    id: String,
    token: String,
    shares: DecimalString,
    side: TakerSide,
    settlement: PrintSettlement,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum PrintSettlement {
    Matched { tx_hash: String, log_index: u64 },
    Unmatched {},
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema_version: u8,
    pub engine_id: String,
    pub archive_manifest_sha256: String,
    pub input_sha256: String,
    pub condition_id: String,
    pub fills: Vec<SignedFill>,
    pub accounting: Accounting,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedFill {
    pub tx_hash: String,
    pub log_index: u64,
    pub block_ms: u64,
    pub match_kind: MatchKind,
    pub shares: DecimalString,
    pub taker_price: DecimalString,
    pub taker: Leg,
    pub maker: Leg,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    pub pseudonymous_address: String,
    pub token: String,
    pub side: TakerSide,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accounting {
    pub positions: Vec<PositionDelta>,
    pub turnover: Turnover,
    pub sign_accuracy: SignAccuracy,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PositionDelta {
    pub pseudonymous_address: String,
    pub up_delta: String,
    pub down_delta: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turnover {
    pub naive_leg_shares: String,
    pub direct_shares: String,
    pub minted_sets: String,
    pub merged_sets: String,
    pub exchange_equivalent_shares: String,
}

/// Exact ratios: agreement / matched count, agreeing / matched shares, and
/// unmatched / all prints. A zero denominator leaves that ratio undefined.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignAccuracy {
    pub prints: usize,
    pub unmatched_prints: usize,
    pub matched_prints: usize,
    pub agreeing_prints: usize,
    pub matched_shares: String,
    pub agreeing_shares: String,
}

#[derive(Default)]
struct Shares {
    up: BigDecimal,
    down: BigDecimal,
}

impl Shares {
    fn credit(&mut self, up: bool, side: TakerSide, shares: &BigDecimal) {
        let balance = if up { &mut self.up } else { &mut self.down };
        match side {
            TakerSide::Buy => *balance += shares,
            TakerSide::Sell => *balance -= shares,
        }
    }
}

fn shares(value: &DecimalString, allow_zero: bool) -> Result<BigDecimal> {
    let checked = decimal(value)?;
    require(
        (allow_zero || !checked.is_zero()) && checked <= 1_000_000_000_000_u64.into(),
        "invalid ledger share quantity",
    )?;
    value
        .as_str()
        .parse()
        .map_err(|_| Error::Invalid("invalid ledger decimal"))
}

fn display(value: &BigDecimal) -> String {
    value.normalized().to_plain_string()
}

type FillId<'a> = (&'a str, u64);

fn accuracy(
    prints: &[Print],
    fills: &BTreeMap<FillId<'_>, &FillRecord>,
    tokens: (&str, &str),
) -> Result<SignAccuracy> {
    let mut ids = BTreeSet::new();
    let mut matched = BTreeSet::new();
    let mut agreeing = 0;
    let mut matched_shares = BigDecimal::default();
    let mut agreeing_shares = BigDecimal::default();
    for print in prints {
        require(
            !print.id.trim().is_empty()
                && ids.insert(print.id.as_str())
                && (print.token == tokens.0 || print.token == tokens.1),
            "invalid or duplicate print",
        )?;
        let size = shares(&print.shares, false)?;
        let PrintSettlement::Matched { tx_hash, log_index } = &print.settlement else {
            continue;
        };
        let id = (tx_hash.as_str(), *log_index);
        let fill = fills
            .get(&id)
            .ok_or(Error::Invalid("print match has no taker leg"))?;
        require(
            matched.insert(id) && print.token == fill.token && size == shares(&fill.size, false)?,
            "print match must be one-to-one with the same token and shares",
        )?;
        matched_shares += &size;
        if print.side == fill.taker_side {
            agreeing += 1;
            agreeing_shares += size;
        }
    }
    Ok(SignAccuracy {
        prints: prints.len(),
        unmatched_prints: prints.len() - matched.len(),
        matched_prints: matched.len(),
        agreeing_prints: agreeing,
        matched_shares: display(&matched_shares),
        agreeing_shares: display(&agreeing_shares),
    })
}

/// Evaluate a versioned, hash-pinned sidecar containing standalone inventory
/// movements and explicit print matches. Archive fills must be paired matches,
/// with one maker per row and mint/merge complementary legs of equal size.
pub fn evaluate(archive: &Archive, bytes: &[u8], input_sha256: &str) -> Result<Report> {
    require(
        bytes.len() as u64 <= super::MAX_PAYLOAD_BYTES,
        "ledger input exceeds size limit",
    )?;
    if sha256_hex(bytes) != input_sha256 {
        return Err(Error::Integrity("fill ledger input"));
    }
    let input: Input = Strict::decode(bytes).map_err(Error::Json)?;
    require(
        input.schema_version == SCHEMA_VERSION
            && input.archive_manifest_sha256 == archive.manifest_sha256(),
        "fill ledger version or archive manifest hash",
    )?;
    let records = archive.records();
    let contract = records
        .contracts
        .iter()
        .find(|contract| contract.condition_id == input.condition_id)
        .ok_or(Error::Invalid("ledger condition is absent from archive"))?;
    let tokens = (contract.up_token.as_str(), contract.down_token.as_str());
    let mut balances = BTreeMap::<&str, Shares>::new();
    let mut all_ids = BTreeSet::new();
    let mut fills = BTreeMap::new();
    let mut signed_fills = Vec::new();
    let mut direct = BigDecimal::default();
    let mut minted = BigDecimal::default();
    let mut merged = BigDecimal::default();

    for fill in &records.fills {
        let id = (fill.tx_hash.as_str(), fill.log_index);
        all_ids.insert(id);
        if fill.token != tokens.0 && fill.token != tokens.1 {
            continue;
        }
        let size = shares(&fill.size, false)?;
        let taker_up = fill.token == tokens.0;
        let (maker_up, maker_side) = match (fill.match_kind, fill.taker_side) {
            (MatchKind::Direct, side) => {
                direct += &size;
                (taker_up, side.opposite())
            }
            (MatchKind::Mint, TakerSide::Buy) => {
                minted += &size;
                (!taker_up, TakerSide::Buy)
            }
            (MatchKind::Merge, TakerSide::Sell) => {
                merged += &size;
                (!taker_up, TakerSide::Sell)
            }
            _ => return Err(Error::Invalid("taker side disagrees with settlement route")),
        };
        balances
            .entry(&fill.taker)
            .or_default()
            .credit(taker_up, fill.taker_side, &size);
        balances
            .entry(&fill.maker)
            .or_default()
            .credit(maker_up, maker_side, &size);
        fills.insert(id, fill);
        signed_fills.push(SignedFill {
            tx_hash: fill.tx_hash.clone(),
            log_index: fill.log_index,
            block_ms: fill.block_ms,
            match_kind: fill.match_kind,
            shares: fill.size.clone(),
            taker_price: fill.price.clone(),
            taker: Leg {
                pseudonymous_address: fill.taker.clone(),
                token: fill.token.clone(),
                side: fill.taker_side,
            },
            maker: Leg {
                pseudonymous_address: fill.maker.clone(),
                token: if maker_up { tokens.0 } else { tokens.1 }.to_owned(),
                side: maker_side,
            },
        });
    }

    let outcome = records
        .outcomes
        .iter()
        .find(|row| row.condition_id == input.condition_id);
    for movement in &input.movements {
        require(
            prefixed_hex(&movement.tx_hash, 64)
                && prefixed_hex(&movement.address, 40)
                && archive.provenance().coverage.contains(movement.block_ms)
                && all_ids.insert((&movement.tx_hash, movement.log_index)),
            "invalid inventory movement or reused event ID",
        )?;
        let balance = balances.entry(&movement.address).or_default();
        match &movement.movement {
            MovementKind::Split { shares: amount } => {
                let amount = shares(amount, false)?;
                balance.up += &amount;
                balance.down += amount;
            }
            MovementKind::Merge { shares: amount } => {
                let amount = shares(amount, false)?;
                balance.up -= &amount;
                balance.down -= amount;
            }
            MovementKind::Redeem {
                up_shares,
                down_shares,
            } => {
                require(
                    outcome.is_some_and(|row| row.resolution_ms <= movement.block_ms),
                    "redemption requires a resolved archived condition",
                )?;
                let up = shares(up_shares, true)?;
                let down = shares(down_shares, true)?;
                require(up != 0 || down != 0, "empty redemption")?;
                balance.up -= up;
                balance.down -= down;
            }
        }
    }

    let sign_accuracy = accuracy(&input.prints, &fills, tokens)?;
    let positions = balances
        .into_iter()
        .map(|(address, balance)| PositionDelta {
            pseudonymous_address: address.to_owned(),
            up_delta: display(&balance.up),
            down_delta: display(&balance.down),
        })
        .collect();
    // Per outcome, offset mint/merge volumes within this condition's archive window.
    let equivalent = &direct + minted.clone().min(merged.clone()) * 2;
    let naive = (&direct + &minted + &merged) * 2;
    Ok(Report {
        schema_version: SCHEMA_VERSION,
        engine_id: ENGINE_ID.to_owned(),
        archive_manifest_sha256: input.archive_manifest_sha256,
        input_sha256: input_sha256.to_owned(),
        condition_id: input.condition_id,
        fills: signed_fills,
        accounting: Accounting {
            positions,
            turnover: Turnover {
                naive_leg_shares: display(&naive),
                direct_shares: display(&direct),
                minted_sets: display(&minted),
                merged_sets: display(&merged),
                exchange_equivalent_shares: display(&equivalent),
            },
            sign_accuracy,
        },
    })
}
