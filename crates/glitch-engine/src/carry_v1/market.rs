//! Cached Hyperliquid spot metadata validation for matched carry.

use std::collections::{HashMap, HashSet};

use glitch_num::Dec;
use serde::{Deserialize, de::IgnoredAny};

use super::{Candle, CarryError, HOUR_MS, validate_candle};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const USDC_INDEX: u64 = 0;
const HYPE_INDEX: u64 = 150;

// IDs frozen from the source cited by the legacy Unit carry study.
const UNIT_TOKENS: &str = include_str!("unit_tokens.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Asset {
    Hype,
    Btc,
    Eth,
    Sol,
}

#[derive(Debug)]
pub struct SpotMarket {
    asset: Asset,
    symbol: String,
    size_decimals: u8,
}

impl SpotMarket {
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    pub fn size_decimals(&self) -> u8 {
        self.size_decimals
    }
    /// Use the coarser of spot and active USDC-margined perp lot precision.
    pub fn common_precision(&self, raw: &[u8]) -> Result<u8, MetadataError> {
        let metadata: PerpMetadata = decode(raw)?;
        if metadata.collateral_token != USDC_INDEX {
            return Err(MetadataError::Perpetual);
        }
        let name = match self.asset {
            Asset::Hype => "HYPE",
            Asset::Btc => "BTC",
            Asset::Eth => "ETH",
            Asset::Sol => "SOL",
        };
        let mut seen = HashSet::new();
        let mut precision = None;
        for row in &metadata.universe {
            if row.name.is_empty() || !seen.insert(&row.name) {
                return Err(MetadataError::Perpetual);
            }
            if row.name == name && !row.is_delisted && row.sz_decimals <= 6 {
                precision = Some(self.size_decimals.min(row.sz_decimals));
            }
        }
        precision.ok_or(MetadataError::Perpetual)
    }

    /// Decode cached exchange candles for this exact spot symbol and UTC window.
    pub fn decode_candles(
        &self,
        raw: &[u8],
        start: u64,
        end: u64,
    ) -> Result<Vec<Candle>, MetadataError> {
        let window_error = MetadataError::Candle(CarryError::CandleWindow);
        let rows: Vec<SpotRow> = decode(raw)?;
        if !start.is_multiple_of(HOUR_MS)
            || !end.is_multiple_of(HOUR_MS)
            || start >= end
            || !(1..=5000).contains(&rows.len())
            || (end - start) / HOUR_MS != rows.len() as u64
        {
            return Err(window_error);
        }
        let decimal =
            |text: &str| Dec::parse(text).map_err(|error| MetadataError::Candle(error.into()));
        let zero = decimal("0")?;
        let mut output = Vec::with_capacity(rows.len());
        for (row, hour) in rows.into_iter().zip((start..end).step_by(HOUR_MS as usize)) {
            if row.symbol != self.symbol
                || row.interval != "1h"
                || row.start != hour
                || row.last_ms != hour + HOUR_MS - 1
            {
                return Err(window_error);
            }
            let candle = Candle {
                start_ms: hour,
                end_ms: hour + HOUR_MS,
                open: decimal(&row.o)?,
                high: decimal(&row.h)?,
                low: decimal(&row.l)?,
                close: decimal(&row.c)?,
                volume: decimal(&row.v)?,
                trades: row.n,
            };
            validate_candle(&candle, zero).map_err(MetadataError::Candle)?;
            output.push(candle);
        }
        Ok(output)
    }
}

#[derive(Debug)]
pub enum MetadataError {
    Size,
    Json(serde_json::Error),
    Token,
    Pair,
    Identity,
    UnitTable,
    Perpetual,
    Candle(CarryError),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    tokens: Vec<Token>,
    universe: Vec<Pair>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Token {
    name: String,
    index: u64,
    sz_decimals: u8,
    wei_decimals: u8,
    token_id: String,
    is_canonical: bool,
    #[serde(rename = "evmContract")]
    _evm_contract: Option<IgnoredAny>,
    #[serde(rename = "fullName")]
    _full_name: Option<IgnoredAny>,
    #[serde(rename = "deployerTradingFeeShare")]
    _deployer_trading_fee_share: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    name: String,
    index: u64,
    tokens: [u64; 2],
    #[serde(rename = "isCanonical")]
    _is_canonical: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitToken {
    asset: Asset,
    name: String,
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PerpMetadata {
    collateral_token: u64,
    universe: Vec<PerpRow>,
    #[serde(rename = "marginTables")]
    _margin_tables: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PerpRow {
    name: String,
    sz_decimals: u8,
    #[serde(default)]
    is_delisted: bool,
    #[serde(rename = "maxLeverage")]
    _max_leverage: Option<IgnoredAny>,
    #[serde(rename = "marginTableId")]
    _margin_table_id: Option<IgnoredAny>,
    #[serde(rename = "onlyIsolated")]
    _only_isolated: Option<IgnoredAny>,
    #[serde(rename = "marginMode")]
    _margin_mode: Option<IgnoredAny>,
    #[serde(rename = "growthMode")]
    _growth_mode: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpotRow {
    #[serde(rename = "t")]
    start: u64,
    #[serde(rename = "T")]
    last_ms: u64,
    #[serde(rename = "s")]
    symbol: String,
    #[serde(rename = "i")]
    interval: String,
    o: String,
    h: String,
    l: String,
    c: String,
    v: String,
    n: u64,
}

fn decode<T: serde::de::DeserializeOwned>(raw: &[u8]) -> Result<T, MetadataError> {
    if raw.len() > MAX_BYTES {
        return Err(MetadataError::Size);
    }
    serde_json::from_slice(raw).map_err(MetadataError::Json)
}

fn valid_token_id(id: &str) -> bool {
    id.strip_prefix("0x").is_some_and(|digits| {
        (1..=32).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

fn unit_identity(asset: Asset) -> Result<UnitToken, MetadataError> {
    let rows: Vec<UnitToken> =
        serde_json::from_str(UNIT_TOKENS).map_err(|_| MetadataError::UnitTable)?;
    let (mut assets, mut names, mut ids) = (HashSet::new(), HashSet::new(), HashSet::new());
    for row in &rows {
        if row.asset == Asset::Hype
            || row.name.is_empty()
            || !valid_token_id(&row.id)
            || !assets.insert(row.asset)
            || !names.insert(&row.name)
            || !ids.insert(row.id.to_ascii_lowercase())
        {
            return Err(MetadataError::UnitTable);
        }
    }
    if assets.len() != 3 {
        return Err(MetadataError::UnitTable);
    }
    rows.into_iter()
        .find(|row| row.asset == asset)
        .ok_or(MetadataError::UnitTable)
}

fn unique_token<'a>(tokens: &'a [Token], name: &str) -> Result<&'a Token, MetadataError> {
    let mut matching = tokens.iter().filter(|token| token.name == name);
    let token = matching.next().ok_or(MetadataError::Identity)?;
    if matching.next().is_some() {
        return Err(MetadataError::Identity);
    }
    Ok(token)
}

/// Validate the complete cached map and resolve the native or Unit spot pair
/// against canonical USDC token 0. Unit tickers alone cannot establish identity.
pub fn resolve_spot_market(raw: &[u8], asset: Asset) -> Result<SpotMarket, MetadataError> {
    let metadata: Metadata = decode(raw)?;
    let mut tokens = HashMap::new();
    let mut ids = HashSet::new();
    for token in &metadata.tokens {
        if token.name.is_empty()
            || !valid_token_id(&token.token_id)
            || token.sz_decimals > 8
            || !(token.sz_decimals..=18).contains(&token.wei_decimals)
            || tokens.insert(token.index, token).is_some()
            || !ids.insert(token.token_id.to_ascii_lowercase())
        {
            return Err(MetadataError::Token);
        }
    }
    let usdc = unique_token(&metadata.tokens, "USDC")?;
    let hype = unique_token(&metadata.tokens, "HYPE")?;
    if usdc.index != USDC_INDEX || !usdc.is_canonical || hype.index != HYPE_INDEX {
        return Err(MetadataError::Identity);
    }
    let base = if asset == Asset::Hype {
        hype
    } else {
        let identity = unit_identity(asset)?;
        let token = unique_token(&metadata.tokens, &identity.name)?;
        if !token.token_id.eq_ignore_ascii_case(&identity.id) {
            return Err(MetadataError::Identity);
        }
        token
    };
    let (mut pair_indices, mut pairs) = (HashSet::new(), HashSet::new());
    let mut hype_pair_found = false;
    let mut symbol = None;
    for pair in metadata.universe {
        let [base_index, quote_index] = pair.tokens;
        let base_token = tokens.get(&base_index).ok_or(MetadataError::Pair)?;
        if base_index == quote_index
            || !tokens.contains_key(&quote_index)
            || !pair_indices.insert(pair.index)
            || !pairs.insert(pair.tokens)
        {
            return Err(MetadataError::Pair);
        }
        if pair.index == 0 {
            if pair.name != "PURR/USDC"
                || pair.tokens != [1, USDC_INDEX]
                || base_token.name != "PURR"
            {
                return Err(MetadataError::Pair);
            }
        } else if pair.name != format!("@{}", pair.index) {
            return Err(MetadataError::Pair);
        }
        hype_pair_found |= pair.tokens == [HYPE_INDEX, USDC_INDEX];
        if pair.tokens == [base.index, USDC_INDEX] {
            symbol = Some(pair.name);
        }
    }
    if !hype_pair_found {
        return Err(MetadataError::Identity);
    }
    Ok(SpotMarket {
        asset,
        symbol: symbol.ok_or(MetadataError::Identity)?,
        size_decimals: base.sz_decimals,
    })
}
