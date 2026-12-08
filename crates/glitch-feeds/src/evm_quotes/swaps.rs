use std::collections::BTreeMap;

use num_bigint::{BigInt, Sign};

use super::{ETH, Failure, Read, RpcResult, Serialize, USDC, Value, address, json, quantity, read};

// keccak256("Swap(address,address,int256,int256,uint160,uint128,int24)")
const SWAP_TOPIC: &str = "0xc42079f94a6350d7e6235f29174924f928cc2ac818eb64fed8004e115fbcca67";
const MAX_LOGS: usize = 256;

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    V3Swap {
        contract: &'a str,
        token0: &'a str,
        token1: &'a str,
    },
}

#[derive(Debug, Serialize)]
pub(super) struct Batch<'a> {
    pub(super) venue: &'a str,
    pub(super) block: Value,
    pub(super) block_hash: Option<String>,
    pub(super) source_time_ms: u64,
    #[serde(flatten)]
    pub(super) observation: Observation<'a>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum Observation<'a> {
    Observed { swaps: Vec<Swap<'a>> },
    Unavailable { reason: Failure },
    NotSupported,
}

#[derive(Debug, Serialize)]
pub(super) struct Swap<'a> {
    token_in: &'a str,
    token_out: &'a str,
    amount_in: String,
    amount_out: String,
    transaction_hash: String,
    log_index: u64,
}

impl Swap<'_> {
    pub(super) fn market_trade(self, source: i64) -> crate::Result<Value> {
        use glitch_num::{Dec, RoundingMode};

        let (side, base, counter) = match (self.token_in, self.token_out) {
            (ETH, USDC) => ("sell", self.amount_in, self.amount_out),
            (USDC, ETH) => ("buy", self.amount_out, self.amount_in),
            _ => return Err("swap tokens do not match ETH/USDC".into()),
        };
        let size = Dec::parse(&format!("{base}e-18"))?;
        let counter = Dec::parse(&format!("{counter}e-6"))?;
        let price = counter.div_round(&size, -8, RoundingMode::HalfEven)?;
        Ok(json!({
            "id": format!("{}:{}", self.transaction_hash, self.log_index),
            "source_time_ms": source, "side": side,
            "size": size.to_canonical_string(), "price": price.to_canonical_string(),
        }))
    }
}

pub(super) fn valid_hash(hash: &str) -> bool {
    hex_digits(Some(hash), 64).is_some()
}

pub(super) fn observe<'a>(
    rpc: &mut impl FnMut(Value) -> RpcResult<Value>,
    source: Option<Source<'a>>,
    block_hash: Option<&str>,
    height: u64,
    rate_limited: &mut bool,
) -> Observation<'a> {
    let Some(source) = source else {
        return Observation::NotSupported;
    };
    let result = if *rate_limited {
        Err(Failure::RateLimited)
    } else {
        fetch(rpc, source, block_hash, height)
    };
    match result {
        Ok(swaps) => Observation::Observed { swaps },
        Err(reason) => {
            *rate_limited |= reason == Failure::RateLimited;
            Observation::Unavailable { reason }
        }
    }
}

fn hex_digits(raw: Option<&str>, width: usize) -> Option<&str> {
    raw?.strip_prefix("0x")
        .filter(|s| s.len() == width && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn fetch<'a>(
    rpc: &mut impl FnMut(Value) -> RpcResult<Value>,
    Source::V3Swap {
        contract,
        token0,
        token1,
    }: Source<'a>,
    block_hash: Option<&str>,
    height: u64,
) -> RpcResult<Vec<Swap<'a>>> {
    if [contract, token0, token1]
        .iter()
        .any(|value| address(value).is_none())
        || token0.eq_ignore_ascii_case(token1)
    {
        return Err(Failure::InvalidConfiguration);
    }
    let block_hash = block_hash.ok_or(Failure::InvalidResponse)?;
    let result = read(rpc, Read::Logs, json!([filter(contract, block_hash)]))?;
    let logs = result
        .as_array()
        .filter(|logs| logs.len() <= MAX_LOGS)
        .ok_or(Failure::InvalidResponse)?;
    let mut swaps = BTreeMap::new();
    for log in logs {
        let field_matches = |field: &str, expected: &str| {
            log[field]
                .as_str()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
        };
        if !field_matches("address", contract)
            || !field_matches("blockHash", block_hash)
            || quantity(log.get("blockNumber"))? != height
            || log["removed"].as_bool() != Some(false)
        {
            return Err(Failure::InvalidResponse);
        }
        let Some([signature, sender, recipient]) = log["topics"].as_array().map(Vec::as_slice)
        else {
            return Err(Failure::InvalidResponse);
        };
        if signature
            .as_str()
            .is_none_or(|value| !value.eq_ignore_ascii_case(SWAP_TOPIC))
            || [sender, recipient].iter().any(|topic| {
                hex_digits(topic.as_str(), 64).is_none_or(|word| !word.starts_with(&"0".repeat(24)))
            })
        {
            return Err(Failure::InvalidResponse);
        }
        let log_index = quantity(log.get("logIndex"))?;
        let transaction_hash = log["transactionHash"]
            .as_str()
            .filter(|hash| hex_digits(Some(hash), 64).is_some())
            .ok_or(Failure::InvalidResponse)?;
        let data = hex_digits(log["data"].as_str(), 320).ok_or(Failure::InvalidResponse)?;
        let (amount0, amount1) = (signed_word(data, 0)?, signed_word(data, 64)?);
        let (token_in, token_out, input, output) = match (amount0.sign(), amount1.sign()) {
            (Sign::Plus, Sign::Minus) => (token0, token1, amount0, amount1),
            (Sign::Minus, Sign::Plus) => (token1, token0, amount1, amount0),
            _ => return Err(Failure::InvalidResponse),
        };
        let swap = Swap {
            token_in,
            token_out,
            amount_in: input.to_string(),
            amount_out: (-output).to_string(),
            transaction_hash: transaction_hash.to_ascii_lowercase(),
            log_index,
        };
        if swaps.insert(log_index, swap).is_some() {
            return Err(Failure::InvalidResponse);
        }
    }
    Ok(swaps.into_values().collect())
}

fn signed_word(data: &str, offset: usize) -> RpcResult<BigInt> {
    let word = data
        .get(offset..offset + 64)
        .ok_or(Failure::InvalidResponse)?;
    let unsigned = BigInt::parse_bytes(word.as_bytes(), 16).ok_or(Failure::InvalidResponse)?;
    if unsigned.bits() == 256 {
        Ok(unsigned - (BigInt::from(1) << 256))
    } else {
        Ok(unsigned)
    }
}

fn filter(contract: &str, block_hash: &str) -> Value {
    json!({"address": contract, "blockHash": block_hash, "topics": [SWAP_TOPIC]})
}

pub(super) const MOCK_CONTRACT: &str = "0x0000000000000000000000000000000000000003";
pub(super) const MOCK_BLOCK_HASH: &str =
    "0x1111111111111111111111111111111111111111111111111111111111111111";

pub(super) fn mock_logs(request: &Value) -> RpcResult<Value> {
    if *request != filter(MOCK_CONTRACT, MOCK_BLOCK_HASH) {
        return Err(Failure::InvalidResponse);
    }
    let log = |index: u8, amount0: i128, amount1: i128| {
        let word = |amount: i128| {
            let pad = if amount < 0 { "f" } else { "0" };
            format!("{}{amount:032x}", pad.repeat(32))
        };
        let price = 1_u128 << 96;
        let liquidity = 10_u128.pow(18);
        let tick = 0;
        json!({
            "address": MOCK_CONTRACT, "blockHash": MOCK_BLOCK_HASH, "blockNumber": "0x1500000",
            "transactionHash": format!("0x{index:064x}"),
            "logIndex": format!("0x{index:x}"), "removed": false,
            "topics": [SWAP_TOPIC, format!("0x{:064x}", 4), format!("0x{:064x}", 5)],
            "data": format!("0x{}{}{price:064x}{liquidity:064x}{tick:064x}", word(amount0), word(amount1)),
        })
    };
    Ok(json!([
        log(2, -248_000_000, 100_000_000_000_000_000),
        log(1, 249_000_000, -100_000_000_000_000_000),
    ]))
}
