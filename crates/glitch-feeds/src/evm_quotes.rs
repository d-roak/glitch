//! Bounded, exact-input quote sampling through an allowlisted EVM ABI.
//! The HTTP route uses only the offline transport.

mod capture;
pub(crate) use capture::capture_amm;

mod operator;
pub(crate) use operator::sample_rpc;

mod rpc;
mod swaps;
pub(crate) mod v3;

use num_bigint::BigUint;
use serde::Serialize;
use serde_json::{Value, json};

const QUOTE_COST_LABEL: &str =
    "Quoter gas units × block base fee only. Excludes priority fee and other transaction costs.";
const SWAP_COST_LABEL: &str =
    "Pool token deltas. Transaction gas and a separate pool fee are unavailable.";

const SELECTOR: &str = "c6a5026a";
const MAX_RUNGS: usize = 8;
const ETH: &str = "0xc02aaa39b223fe8d0a0e5c4f27ead9083c756cc2";
const USDC: &str = "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48";

#[derive(Clone, Copy)]
enum Abi {
    QuoterV2 { fee_pips: u32 },
}

struct Venue<'a> {
    id: &'a str,
    contract: &'a str,
    abi: Abi,
    swaps: Option<swaps::Source<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Failure {
    InvalidConfiguration,
    InvalidResponse,
    RpcError,
    Reverted,
    RateLimited,
    Transport,
}

#[derive(Clone, Copy)]
pub(crate) enum Read {
    ChainId,
    BlockNumber,
    Block,
    Call,
    Logs,
}

impl Read {
    fn method(self) -> &'static str {
        match self {
            Self::ChainId => "eth_chainId",
            Self::BlockNumber => "eth_blockNumber",
            Self::Block => "eth_getBlockByNumber",
            Self::Call => "eth_call",
            Self::Logs => "eth_getLogs",
        }
    }
}

pub(crate) type RpcResult<T> = Result<T, Failure>;

pub(crate) fn read(
    rpc: &mut impl FnMut(Value) -> RpcResult<Value>,
    method: Read,
    params: Value,
) -> RpcResult<Value> {
    let reply =
        rpc(json!({"jsonrpc": "2.0", "id": 1, "method": method.method(), "params": params}))?;
    if reply.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || reply.get("id").and_then(Value::as_u64) != Some(1)
    {
        return Err(Failure::InvalidResponse);
    }
    match (reply.get("result"), reply.get("error")) {
        (Some(result), None) => Ok(result.clone()),
        (None, Some(error)) if error.get("message").and_then(Value::as_str).is_some() => {
            match error.get("code").and_then(Value::as_i64) {
                Some(3) if matches!(method, Read::Call) => Err(Failure::Reverted),
                Some(_) => Err(Failure::RpcError),
                None => Err(Failure::InvalidResponse),
            }
        }
        _ => Err(Failure::InvalidResponse),
    }
}

fn quantity(value: Option<&Value>) -> RpcResult<u64> {
    let digits = value
        .and_then(Value::as_str)
        .and_then(|s| s.strip_prefix("0x"))
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .filter(|s| *s == "0" || !s.starts_with('0'))
        .ok_or(Failure::InvalidResponse)?;
    u64::from_str_radix(digits, 16).map_err(|_| Failure::InvalidResponse)
}

fn address(raw: &str) -> Option<&str> {
    raw.strip_prefix("0x").filter(|hex| {
        hex.len() == 40
            && hex.bytes().all(|c| c.is_ascii_hexdigit())
            && hex.bytes().any(|c| c != b'0')
    })
}

fn calldata(abi: Abi, token_in: &str, token_out: &str, amount: u128) -> RpcResult<String> {
    let Abi::QuoterV2 { fee_pips } = abi;
    let input = address(token_in).ok_or(Failure::InvalidConfiguration)?;
    let output = address(token_out).ok_or(Failure::InvalidConfiguration)?;
    if input.eq_ignore_ascii_case(output) || fee_pips >= 1_000_000 {
        return Err(Failure::InvalidConfiguration);
    }
    let limit = 0;
    Ok(format!(
        "0x{SELECTOR}{input:0>64}{output:0>64}{amount:064x}{fee_pips:064x}{limit:064x}"
    ))
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Quote {
    // Canonical hex quantities preserve full ABI uint256 values in JSON.
    amount_out: String,
    quoter_gas_units: String,
    estimated_base_fee_wei: Option<String>,
}

fn reply_quote(result: &Value, base_fee: Option<u64>) -> RpcResult<Quote> {
    let words = result
        .as_str()
        .and_then(|s| s.strip_prefix("0x"))
        .filter(|s| s.len() == 256 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or(Failure::InvalidResponse)?;
    let word = |range| words.get(range).ok_or(Failure::InvalidResponse);
    if !word(64..88)?.bytes().all(|c| c == b'0') || !word(128..184)?.bytes().all(|c| c == b'0') {
        return Err(Failure::InvalidResponse);
    }
    let hex_quantity = |word: &str| {
        let digits = word.trim_start_matches('0').to_ascii_lowercase();
        if digits.is_empty() {
            "0x0".into()
        } else {
            format!("0x{digits}")
        }
    };
    let amount_out = hex_quantity(word(0..64)?);
    if amount_out == "0x0" {
        return Err(Failure::InvalidResponse);
    }
    let gas_word = word(192..256)?;
    let estimated_base_fee_wei = base_fee
        .map(|fee| -> RpcResult<String> {
            let gas =
                BigUint::parse_bytes(gas_word.as_bytes(), 16).ok_or(Failure::InvalidResponse)?;
            Ok((gas * fee).to_string())
        })
        .transpose()?;
    Ok(Quote {
        amount_out,
        quoter_gas_units: hex_quantity(gas_word),
        estimated_base_fee_wei,
    })
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Sample {
    Quoted { quote: Quote },
    Unavailable { reason: Failure },
}

#[derive(Debug, Serialize)]
struct QuoteBatch<'a> {
    chain_id: u64,
    block: Value,
    block_hash: String,
    block_base_fee_wei: Option<String>,
    source_time_ms: u64,
    samples: Vec<QuoteRow<'a>>,
    swap_logs: Vec<swaps::Batch<'a>>,
}

#[derive(Debug, Serialize)]
struct QuoteRow<'a> {
    venue: &'a str,
    kind: &'static str,
    token_in: &'a str,
    token_out: &'a str,
    amount_in: String,
    source_time_ms: u64,
    block: Value,
    configured_fee_pips: u32,
    sample: Sample,
}

struct Snapshot {
    block: Value,
    height: u64,
    header: Value,
    source_time_ms: u64,
}

fn snapshot(rpc: &mut impl FnMut(Value) -> RpcResult<Value>, chain_id: u64) -> RpcResult<Snapshot> {
    if quantity(Some(&read(rpc, Read::ChainId, json!([]))?))? != chain_id {
        return Err(Failure::InvalidConfiguration);
    }
    let block = read(rpc, Read::BlockNumber, json!([]))?;
    let height = quantity(Some(&block))?;
    let header = read(rpc, Read::Block, json!([block, false]))?;
    if quantity(header.get("number"))? != height {
        return Err(Failure::InvalidResponse);
    }
    let source_time_ms = quantity(header.get("timestamp"))?
        .checked_mul(1000)
        .ok_or(Failure::InvalidResponse)?;

    Ok(Snapshot {
        block,
        height,
        header,
        source_time_ms,
    })
}

fn read_config(path: &std::path::Path) -> crate::Result<String> {
    use std::io::Read as _;

    const MAX_CONFIG: u64 = 16 * 1024;
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_CONFIG + 1).read_to_string(&mut text))
        .map_err(|_| "cannot read EVM RPC configuration")?;
    if text.len() as u64 > MAX_CONFIG {
        return Err("EVM RPC configuration exceeds size limit".into());
    }
    Ok(text)
}

pub(crate) fn check_rpc(path: &std::path::Path) -> crate::Result<Value> {
    let text = read_config(path)?;
    let report = || {
        let mut transport = rpc::Transport::parse(&text)?;
        let chain_id = transport.chain_id;
        let snapshot = snapshot(&mut |request| transport.request(request), chain_id)?;
        Ok(json!({
            "chain_id": chain_id,
            "block_number": snapshot.height,
            "source_time_ms": snapshot.source_time_ms,
        }))
    };
    report().map_err(|reason: Failure| format!("EVM RPC check failed: {reason:?}").into())
}

fn sample<'a>(
    rpc: &mut impl FnMut(Value) -> RpcResult<Value>,
    chain_id: u64,
    venues: &[Venue<'a>],
    directions: [(&'a str, &'a str, &[u128]); 2],
) -> RpcResult<QuoteBatch<'a>> {
    let [(base, quote, _), (reverse_in, reverse_out, _)] = directions;
    if venues.is_empty()
        || venues.len() > 8
        || !base.eq_ignore_ascii_case(reverse_out)
        || !quote.eq_ignore_ascii_case(reverse_in)
    {
        return Err(Failure::InvalidConfiguration);
    }
    for (input, output, sizes) in directions {
        let first = *sizes.first().ok_or(Failure::InvalidConfiguration)?;
        if sizes.len() > MAX_RUNGS
            || first == 0
            || sizes
                .iter()
                .zip(sizes.iter().skip(1))
                .any(|(left, right)| left >= right)
        {
            return Err(Failure::InvalidConfiguration);
        }
        for venue in venues {
            if address(venue.contract).is_none() {
                return Err(Failure::InvalidConfiguration);
            }
            calldata(venue.abi, input, output, first)?;
        }
    }
    let Snapshot {
        block,
        height,
        header,
        source_time_ms,
    } = snapshot(rpc, chain_id)?;

    let block_hash = header
        .get("hash")
        .and_then(Value::as_str)
        .filter(|hash| swaps::valid_hash(hash))
        .ok_or(Failure::InvalidResponse)?;
    let call_block = json!({"blockHash": block_hash, "requireCanonical": true});
    let base_fee = header
        .get("baseFeePerGas")
        .map(|value| quantity(Some(value)))
        .transpose()?;
    let mut rows = Vec::new();
    let mut rate_limited = false;
    for venue in venues {
        let Abi::QuoterV2 { fee_pips } = venue.abi;
        for (input, output, sizes) in directions {
            for &size in sizes {
                let result = if rate_limited {
                    Err(Failure::RateLimited)
                } else {
                    let data = calldata(venue.abi, input, output, size)?;
                    read(
                        rpc,
                        Read::Call,
                        json!([{"to": venue.contract, "data": data}, call_block]),
                    )
                    .and_then(|value| reply_quote(&value, base_fee))
                };
                rate_limited |= result == Err(Failure::RateLimited);
                let sample = match result {
                    Ok(quote) => Sample::Quoted { quote },
                    Err(reason) => Sample::Unavailable { reason },
                };
                rows.push(QuoteRow {
                    venue: venue.id,
                    kind: "pamm",
                    token_in: input,
                    token_out: output,
                    amount_in: size.to_string(),
                    source_time_ms,
                    block: block.clone(),
                    configured_fee_pips: fee_pips,
                    sample,
                });
            }
        }
    }
    let mut swap_logs = Vec::new();
    for venue in venues {
        let observation = swaps::observe(rpc, venue.swaps, block_hash, height, &mut rate_limited);
        swap_logs.push(swaps::Batch {
            venue: venue.id,
            block: block.clone(),
            block_hash: block_hash.to_owned(),
            source_time_ms,
            observation,
        });
    }
    Ok(QuoteBatch {
        chain_id,
        block,
        block_hash: block_hash.to_owned(),
        block_base_fee_wei: base_fee.map(|fee| fee.to_string()),
        source_time_ms,
        samples: rows,
        swap_logs,
    })
}

const MOCK_VENUES: [Venue<'static>; 2] = [
    Venue {
        id: "mock-pamm-a",
        contract: "0x0000000000000000000000000000000000000001",
        abi: Abi::QuoterV2 { fee_pips: 500 },
        swaps: Some(swaps::Source::V3Swap {
            contract: swaps::MOCK_CONTRACT,
            token0: USDC,
            token1: ETH,
        }),
    },
    Venue {
        id: "mock-pamm-b",
        contract: "0x0000000000000000000000000000000000000002",
        abi: Abi::QuoterV2 { fee_pips: 3000 },
        swaps: None,
    },
];

const MOCK_DIRECTIONS: [(&str, &str, &[u128]); 2] = [
    (
        ETH,
        USDC,
        &[
            100_000_000_000_000_000,
            1_000_000_000_000_000_000,
            5_000_000_000_000_000_000,
        ],
    ),
    (USDC, ETH, &[250_000_000, 2_500_000_000, 12_500_000_000]),
];

pub(crate) fn mock_quotes() -> crate::http::Response {
    match mock_batch().and_then(|batch| Ok((json!(batch), v3::mock_view(&batch)?))) {
        Ok((Value::Object(mut body), v3)) => {
            body.extend([
                ("label".into(), json!("MOCK DATA")),
                ("cost_labels".into(), json!({
                    "quote_gas": QUOTE_COST_LABEL,
                    "quote_fee": "Configured fee pips are a quoter ABI argument. Mock outputs include the synthetic pool fee.",
                    "swaps": SWAP_COST_LABEL,
                })),
                ("concentrated_pool".into(), v3),
                ("live_eligible".into(), json!(false)),
                ("pair".into(), json!("ETH/USDC")),
                ("token_decimals".into(), json!({ (ETH): 18, (USDC): 6 })),
            ]);
            (200, Value::Object(body))
        }
        Ok(_) | Err(_) => crate::http::error(500, "invalid EVM mock quote fixture"),
    }
}

fn mock_batch() -> RpcResult<QuoteBatch<'static>> {
    sample(&mut mock_rpc, 1, &MOCK_VENUES, MOCK_DIRECTIONS)
}

pub(crate) const MOCK_PAIR: &str = "ETH-USDC";

pub(crate) fn market_venues() -> [Value; MOCK_VENUES.len()] {
    MOCK_VENUES.map(|venue| {
        json!({
            "id": venue.id, "kind": "pamm", "symbol": MOCK_PAIR,
            "instrument": "spot", "native_quote_currency": "USDC",
        })
    })
}

pub(crate) fn market_venue_ids() -> [&'static str; MOCK_VENUES.len()] {
    MOCK_VENUES.map(|venue| venue.id)
}

pub(crate) fn has_market_venue(id: &str) -> bool {
    MOCK_VENUES.iter().any(|venue| venue.id == id)
}

pub(crate) fn market_ladder(id: &str, now: i64) -> crate::Result<Value> {
    use glitch_num::{Dec, RoundingMode};

    let batch = mock_batch().map_err(|_| "invalid EVM mock quote fixture")?;
    let source = i64::try_from(batch.source_time_ms)?;
    let mut quotes = Vec::new();
    let mut failures = Vec::new();
    for row in batch.samples.into_iter().filter(|row| row.venue == id) {
        let amount_in = Dec::parse(&row.amount_in)?;
        match row.sample {
            Sample::Quoted { quote } => {
                let digits = quote
                    .amount_out
                    .strip_prefix("0x")
                    .ok_or("invalid output")?;
                let amount_out = Dec::parse(&u128::from_str_radix(digits, 16)?.to_string())?;
                let sell = row.token_in == ETH;
                let (base, counter) = if sell {
                    (amount_in, amount_out)
                } else {
                    (amount_out, amount_in)
                };
                let size = base.div_round(&Dec::parse("1e18")?, -18, RoundingMode::HalfEven)?;
                let counter = counter.div_round(&Dec::parse("1e6")?, -6, RoundingMode::HalfEven)?;
                let price = counter.div_round(&size, -8, RoundingMode::HalfEven)?;
                let observed = json!({"status": "ok", "price": price.to_canonical_string()});
                let missing = json!({"status": "missing"});
                let (bid, ask) = if sell {
                    (observed, missing)
                } else {
                    (missing, observed)
                };
                quotes.push((
                    size,
                    json!({
                        "size": size.to_canonical_string(), "source_time_ms": source,
                        "bid": bid, "ask": ask, "quoter_gas_units": quote.quoter_gas_units,
                        "estimated_base_fee_wei": quote.estimated_base_fee_wei,
                    }),
                ));
            }
            Sample::Unavailable { reason } => failures.push(json!({
                "token_in": row.token_in, "amount_in_atomic": row.amount_in,
                "source_time_ms": source, "reason": reason,
            })),
        }
    }
    quotes.sort_by(|(left, _), (right, _)| left.compare(right));
    let quotes: Vec<_> = quotes.into_iter().map(|(_, row)| row).collect();
    let venue = MOCK_VENUES
        .iter()
        .find(|venue| venue.id == id)
        .ok_or("unknown EVM venue")?;
    let Abi::QuoterV2 { fee_pips } = venue.abi;
    Ok(json!({
        "status": crate::markets::freshness(source, now), "source_time_ms": source,
        "time_basis": "block", "block": batch.block, "quotes": quotes, "failures": failures,
        "block_hash": batch.block_hash, "block_base_fee_wei": batch.block_base_fee_wei,
        "fee": { "configured_fee_pips": fee_pips, "label": "Mock pool fee included in sampled amounts" },
        "gas": { "label": QUOTE_COST_LABEL },
    }))
}

/// Project validated block logs into the dashboard trade schema.
pub(crate) fn market_trades(id: &str, now: i64) -> crate::Result<Value> {
    let batch = mock_batch().map_err(|_| "invalid EVM mock quote fixture")?;
    let logs = batch
        .swap_logs
        .into_iter()
        .find(|logs| logs.venue == id)
        .ok_or("unknown EVM venue")?;
    let source = i64::try_from(logs.source_time_ms)?;
    let swaps = match logs.observation {
        swaps::Observation::Observed { swaps } => swaps,
        swaps::Observation::Unavailable { reason } => {
            return Ok(json!({"status": "missing", "source_time_ms": source, "reason": reason}));
        }
        swaps::Observation::NotSupported => return Ok(json!({"status": "not_supported"})),
    };

    let first = swaps.len().saturating_sub(50);
    let trades = swaps
        .into_iter()
        .skip(first)
        .map(|swap| swap.market_trade(source))
        .collect::<crate::Result<Vec<_>>>()?;
    Ok(json!({
        "status": crate::markets::freshness(source, now), "source_time_ms": source,
        "time_basis": "block", "block": logs.block, "block_hash": logs.block_hash, "trades": trades,
        "costs": { "label": SWAP_COST_LABEL },
    }))
}

fn mock_rpc(request: Value) -> RpcResult<Value> {
    let params = request
        .get("params")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or(Failure::InvalidResponse)?;
    let result = match (request.get("method").and_then(Value::as_str), params) {
        (Some("eth_chainId"), []) => json!("0x1"),
        (Some("eth_blockNumber"), []) => json!("0x1500000"),
        (Some("eth_getBlockByNumber"), [block, transactions])
            if block == "0x1500000" && transactions == false =>
        {
            json!({"number": "0x1500000", "timestamp": "0x67748580", "hash": swaps::MOCK_BLOCK_HASH, "baseFeePerGas": "0x4a817c800"})
        }
        (Some("eth_getLogs"), [filter]) => swaps::mock_logs(filter)?,
        (Some("eth_call"), [call, block])
            if *block == json!({"blockHash": swaps::MOCK_BLOCK_HASH, "requireCanonical": true}) =>
        {
            mock_call(call)?
        }
        _ => return Err(Failure::InvalidResponse),
    };
    if result.is_null() {
        return Ok(
            json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 3, "message": "execution reverted"}}),
        );
    }
    Ok(json!({"jsonrpc": "2.0", "id": 1, "result": result}))
}

fn mock_call(call: &Value) -> RpcResult<Value> {
    let data = call
        .get("data")
        .and_then(Value::as_str)
        .ok_or(Failure::InvalidResponse)?;
    let (venue_index, venue) = MOCK_VENUES
        .iter()
        .enumerate()
        .find(|(_, venue)| call.get("to").and_then(Value::as_str) == Some(venue.contract))
        .ok_or(Failure::InvalidResponse)?;
    let (direction, rung) = MOCK_DIRECTIONS
        .iter()
        .enumerate()
        .find_map(|(direction, (input, output, sizes))| {
            sizes
                .iter()
                .position(|&size| {
                    calldata(venue.abi, input, output, size).is_ok_and(|expected| expected == data)
                })
                .map(|rung| (direction, rung))
        })
        .ok_or(Failure::InvalidResponse)?;
    let outputs = [
        [
            [249_000_000, 2_470_000_000, 11_800_000_000],
            [
                99_000_000_000_000_000,
                980_000_000_000_000_000,
                4_800_000_000_000_000_000,
            ],
        ],
        [
            [248_000_000, 2_480_000_000, 0],
            [98_000_000_000_000_000, 985_000_000_000_000_000, 0],
        ],
    ];
    let out: u64 = *outputs
        .get(venue_index)
        .and_then(|directions| directions.get(direction))
        .and_then(|sizes| sizes.get(rung))
        .ok_or(Failure::InvalidResponse)?;
    if out == 0 {
        return Ok(Value::Null);
    }
    let price = 1_u128 << 96;
    let ticks = 0;
    let gas = 82_000 + 5_000 * rung;
    Ok(json!(format!(
        "0x{out:064x}{price:064x}{ticks:064x}{gas:064x}"
    )))
}

#[cfg(test)]
mod tests;
