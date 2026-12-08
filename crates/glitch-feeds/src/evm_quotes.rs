//! Bounded, exact-input quote sampling through an allowlisted EVM ABI.
//! The HTTP route uses only the offline transport.

use serde::Serialize;
use serde_json::{Value, json};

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Failure {
    InvalidConfiguration,
    InvalidResponse,
    RpcError,
    Reverted,
    RateLimited,
}

#[derive(Clone, Copy)]
enum Read {
    ChainId,
    BlockNumber,
    Block,
    Call,
}

impl Read {
    fn method(self) -> &'static str {
        match self {
            Self::ChainId => "eth_chainId",
            Self::BlockNumber => "eth_blockNumber",
            Self::Block => "eth_getBlockByNumber",
            Self::Call => "eth_call",
        }
    }
}

type RpcResult<T> = Result<T, Failure>;

fn read(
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
}

fn reply_quote(result: &Value) -> RpcResult<Quote> {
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
    Ok(Quote {
        amount_out,
        quoter_gas_units: hex_quantity(word(192..256)?),
    })
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Sample {
    Quoted { quote: Quote },
    Unavailable { reason: Failure },
}

fn sample(
    rpc: &mut impl FnMut(Value) -> RpcResult<Value>,
    chain_id: u64,
    venues: &[Venue<'_>],
    directions: [(&str, &str, &[u128]); 2],
) -> RpcResult<Value> {
    if venues.is_empty() || venues.len() > 8 {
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
                        json!([{"to": venue.contract, "data": data}, block]),
                    )
                    .and_then(|value| reply_quote(&value))
                };
                rate_limited |= result == Err(Failure::RateLimited);
                let sample = match result {
                    Ok(quote) => Sample::Quoted { quote },
                    Err(reason) => Sample::Unavailable { reason },
                };
                rows.push(json!({
                    "venue": venue.id, "kind": "pamm", "token_in": input, "token_out": output,
                    "amount_in": size.to_string(), "source_time_ms": source_time_ms,
                    "block": block, "configured_fee_pips": fee_pips, "sample": sample,
                }));
            }
        }
    }
    Ok(
        json!({"chain_id": chain_id, "block": block, "source_time_ms": source_time_ms, "samples": rows}),
    )
}

const MOCK_VENUES: [Venue<'static>; 2] = [
    Venue {
        id: "mock-pamm-a",
        contract: "0x0000000000000000000000000000000000000001",
        abi: Abi::QuoterV2 { fee_pips: 500 },
    },
    Venue {
        id: "mock-pamm-b",
        contract: "0x0000000000000000000000000000000000000002",
        abi: Abi::QuoterV2 { fee_pips: 3000 },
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
    match sample(&mut mock_rpc, 1, &MOCK_VENUES, MOCK_DIRECTIONS) {
        Ok(Value::Object(mut body)) => {
            body.extend([
                ("label".into(), json!("MOCK DATA")),
                ("live_eligible".into(), json!(false)),
                ("pair".into(), json!("ETH/USDC")),
                ("token_decimals".into(), json!({ (ETH): 18, (USDC): 6 })),
            ]);
            (200, Value::Object(body))
        }
        Ok(_) | Err(_) => crate::http::error(500, "invalid EVM mock quote fixture"),
    }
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
            json!({"number": "0x1500000", "timestamp": "0x67748580"})
        }
        (Some("eth_call"), [call, block]) if block == "0x1500000" => mock_call(call)?,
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
