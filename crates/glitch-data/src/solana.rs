//! Offline validation of finalized Solana token-safety observations.

use base64::Engine;
use serde::Deserialize;
use std::collections::BTreeSet;

const TOKEN: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
const TOKEN_2022: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
const RANK_LIMIT: usize = 20;

mod cpmm;
pub use cpmm::{CpmmLpSupply, cpmm_lp_supply};

/// Exact share of total mint supply. The selected pool vault is excluded from
/// the ranked numerator. Accounts controlled by the same owner are distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Concentration {
    pub amount: u64,
    pub supply: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SafetyFeatures {
    pub mint_authority_present: bool,
    pub freeze_authority_present: bool,
    pub decimals: u8,
    pub top_one: Concentration,
    pub top_ten: Concentration,
    pub transfer_fee_config: bool,
    pub transfer_hook: bool,
    pub first_slot: u64,
    pub last_slot: u64,
}

#[derive(Debug)]
pub enum Error {
    Json(serde_json::Error),
    Invalid(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid Solana RPC JSON: {error}"),
            Self::Invalid(reason) => write!(formatter, "invalid Solana evidence: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    jsonrpc: String,
    id: u64,
    result: ContextValue<T>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextValue<T> {
    context: Context,
    value: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Context {
    slot: u64,
    #[serde(rename = "apiVersion")]
    _api_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    data: (String, String),
    executable: bool,
    owner: String,
    #[serde(rename = "lamports")]
    _lamports: u64,
    #[serde(rename = "rentEpoch")]
    _rent_epoch: u64,
    space: Option<usize>,
}

// UI fields are parsed for shape. All feature arithmetic uses raw units.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Supply {
    amount: String,
    decimals: u8,
    #[serde(rename = "uiAmount")]
    ui_amount: serde_json::Value,
    #[serde(rename = "uiAmountString")]
    _ui_amount_string: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ranked {
    address: String,
    amount: String,
    decimals: u8,
    #[serde(rename = "uiAmount")]
    ui_amount: serde_json::Value,
    #[serde(rename = "uiAmountString")]
    _ui_amount_string: String,
}

struct Mint {
    mint_authority_present: bool,
    freeze_authority_present: bool,
    supply: u64,
    decimals: u8,
    transfer_fee_config: bool,
    transfer_hook: bool,
}

fn response<T: serde::de::DeserializeOwned>(bytes: &[u8], id: u64) -> Result<(u64, T), Error> {
    let envelope: Envelope<T> = serde_json::from_slice(bytes).map_err(Error::Json)?;
    if envelope.jsonrpc != "2.0" || envelope.id != id || envelope.result.context.slot == 0 {
        return Err(Error::Invalid("RPC version, response ID or context slot"));
    }
    Ok((envelope.result.context.slot, envelope.result.value))
}

/// Validate a canonical base58 public key encoding of 32 bytes.
pub fn is_pubkey(address: &str) -> bool {
    pubkey_bytes(address).is_some()
}

fn pubkey_bytes(address: &str) -> Option<[u8; 32]> {
    const ALPHABET: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    if !(32..=44).contains(&address.len()) {
        return None;
    }
    let zeros = address.bytes().take_while(|&byte| byte == b'1').count();
    let mut decoded = [0_u8; 32];
    for digit in address.bytes().skip(zeros) {
        let index = ALPHABET.iter().position(|&byte| byte == digit)?;
        let mut carry = index as u16;
        for byte in &mut decoded {
            carry += u16::from(*byte) * 58;
            *byte = carry as u8;
            carry >>= 8;
        }
        if carry != 0 {
            return None;
        }
    }
    decoded.reverse();
    (decoded.iter().take_while(|&&byte| byte == 0).count() == zeros).then_some(decoded)
}

impl Account {
    fn bytes(&self) -> Option<Vec<u8>> {
        if self.executable || self.data.1 != "base64" {
            return None;
        }
        let bytes = base64::prelude::BASE64_STANDARD.decode(&self.data.0).ok()?;
        if self.space.is_some_and(|space| space != bytes.len()) {
            return None;
        }
        Some(bytes)
    }
}

fn read_mint(account: Account) -> Option<Mint> {
    let bytes = account.bytes()?;
    let (base, tail) = bytes.split_first_chunk::<82>()?;
    let (transfer_fee_config, transfer_hook) = match account.owner.as_str() {
        TOKEN | TOKEN_2022 if tail.is_empty() => (false, false),
        TOKEN_2022 => mint_extensions(tail)?,
        _ => return None,
    };
    (base.get(45) == Some(&1)).then_some(())?;
    Some(Mint {
        mint_authority_present: authority(base.get(..4)?)?,
        freeze_authority_present: authority(base.get(46..50)?)?,
        supply: u64::from_le_bytes(base.get(36..44)?.try_into().ok()?),
        decimals: *base.get(44)?,
        transfer_fee_config,
        transfer_hook,
    })
}

fn authority(tag: &[u8]) -> Option<bool> {
    match tag {
        [0, 0, 0, 0] => Some(false),
        [1, 0, 0, 0] => Some(true),
        _ => None,
    }
}

fn mint_extensions(tail: &[u8]) -> Option<(bool, bool)> {
    // Extended mints pad to the 165-byte token-account length, followed by
    // account type 1 (mint), then u16 little-endian type/length/value records.
    let (padding, rest) = tail.split_first_chunk::<83>()?;
    let (account_type, mut extensions) = rest.split_first()?;
    if *account_type != 1 || extensions.is_empty() || padding.iter().any(|&byte| byte != 0) {
        return None;
    }
    let mut fee = false;
    let mut hook = false;
    while !extensions.is_empty() {
        let (&[type_low, type_high, len_low, len_high], rest) =
            extensions.split_first_chunk::<4>()?;
        let size = usize::from(u16::from_le_bytes([len_low, len_high]));
        let (payload, remaining) = rest.split_at_checked(size)?;
        match u16::from_le_bytes([type_low, type_high]) {
            1 if !fee && size == 108 => {
                // Older and newer basis points are the last u16 of each fee record.
                for field in [payload.get(88..90)?, payload.get(106..108)?] {
                    if u16::from_le_bytes(field.try_into().ok()?) > 10_000 {
                        return None;
                    }
                }
                fee = true;
            }
            14 if !hook && size == 64 => hook = true,
            _ => return None,
        }
        extensions = remaining;
    }
    Some((fee, hook))
}

fn raw_amount(amount: &str, ui_amount: &serde_json::Value) -> Result<u64, Error> {
    if !amount.bytes().all(|byte| byte.is_ascii_digit())
        || !(ui_amount.is_null() || ui_amount.is_number())
    {
        return Err(Error::Invalid("token amount"));
    }
    amount
        .parse()
        .map_err(|_| Error::Invalid("raw token amount"))
}

/// Replay the responses recorded for one mint, in recorder request-ID order
/// (account info, supply, largest accounts). The caller must bind the archived
/// requests to that mint and supply the independently verified pool vault.
/// The slot span is an explicit study parameter. The caller must also compare
/// the newest slot and capture times against its decision-time freshness rule.
pub fn token_safety(
    pool_vault: &str,
    account_response: &[u8],
    supply_response: &[u8],
    largest_response: &[u8],
    max_slot_span: u64,
) -> Result<SafetyFeatures, Error> {
    if !is_pubkey(pool_vault) {
        return Err(Error::Invalid("pool vault address"));
    }
    let (first_slot, account) = response(account_response, 1)?;
    let (supply_slot, supply): (_, Supply) = response(supply_response, 2)?;
    let (last_slot, ranked): (_, Vec<Ranked>) = response(largest_response, 3)?;
    if first_slot > supply_slot || supply_slot > last_slot || last_slot - first_slot > max_slot_span
    {
        return Err(Error::Invalid("inconsistent observation slots"));
    }
    let mint = read_mint(account).ok_or(Error::Invalid("unsupported or malformed mint account"))?;
    if mint.decimals != supply.decimals
        || mint.supply == 0
        || mint.supply != raw_amount(&supply.amount, &supply.ui_amount)?
    {
        return Err(Error::Invalid("inconsistent or zero supply"));
    }
    let (top_one, top_ten) = concentration(&ranked, pool_vault, &mint)?;
    Ok(SafetyFeatures {
        mint_authority_present: mint.mint_authority_present,
        freeze_authority_present: mint.freeze_authority_present,
        decimals: mint.decimals,
        top_one,
        top_ten,
        transfer_fee_config: mint.transfer_fee_config,
        transfer_hook: mint.transfer_hook,
        first_slot,
        last_slot,
    })
}

fn concentration(
    ranked: &[Ranked],
    pool_vault: &str,
    mint: &Mint,
) -> Result<(Concentration, Concentration), Error> {
    if !(1..=RANK_LIMIT).contains(&ranked.len()) {
        return Err(Error::Invalid("largest accounts count"));
    }
    let mut seen = BTreeSet::new();
    let mut previous = mint.supply;
    let mut total = 0_u64;
    let mut non_vault = Vec::new();
    for row in ranked {
        let amount = raw_amount(&row.amount, &row.ui_amount)?;
        if row.decimals != mint.decimals
            || !is_pubkey(&row.address)
            || !seen.insert(&row.address)
            || amount > previous
        {
            return Err(Error::Invalid(
                "largest accounts order, identity or decimals",
            ));
        }
        previous = amount;
        total = total
            .checked_add(amount)
            .filter(|&sum| sum <= mint.supply)
            .ok_or(Error::Invalid("largest accounts exceed supply"))?;
        if row.address != pool_vault {
            non_vault.push(amount);
        }
    }
    if ranked.len() < RANK_LIMIT && total != mint.supply {
        return Err(Error::Invalid(
            "short largest-accounts list does not account for supply",
        ));
    }
    let share = |amount| Concentration {
        amount,
        supply: mint.supply,
    };
    Ok((
        share(non_vault.first().copied().unwrap_or(0)),
        share(non_vault.iter().take(10).sum()),
    ))
}
