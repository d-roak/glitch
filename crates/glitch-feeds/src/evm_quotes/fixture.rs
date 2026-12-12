use serde_json::{Value, json};

use super::{
    Abi, Failure, RpcResult, Venue, calldata,
    swaps::{self, SWAP_TOPIC},
};

pub(super) const ETH: &str = "0xc02aaa39b223fe8d0a0e5c4f27ead9083c756cc2";
pub(super) const USDC: &str = "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48";

pub(super) const VENUES: [Venue<'static>; 2] = [
    Venue {
        id: "fixture-pamm-a",
        contract: "0x0000000000000000000000000000000000000001",
        abi: Abi::QuoterV2 { fee_pips: 500 },
        swaps: Some(swaps::Source::V3Swap {
            contract: CONTRACT,
            token0: USDC,
            token1: ETH,
        }),
    },
    Venue {
        id: "fixture-pamm-b",
        contract: "0x0000000000000000000000000000000000000002",
        abi: Abi::QuoterV2 { fee_pips: 3000 },
        swaps: None,
    },
];

pub(super) const DIRECTIONS: [(&str, &str, &[u128]); 2] = [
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

pub(super) fn rpc(request: Value) -> RpcResult<Value> {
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
            json!({"number": "0x1500000", "timestamp": "0x67748580", "hash": BLOCK_HASH, "baseFeePerGas": "0x4a817c800"})
        }
        (Some("eth_getLogs"), [filter]) => logs(filter)?,
        (Some("eth_call"), [call, block])
            if *block == json!({"blockHash": BLOCK_HASH, "requireCanonical": true}) =>
        {
            eth_call(call)?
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

fn eth_call(call: &Value) -> RpcResult<Value> {
    let data = call
        .get("data")
        .and_then(Value::as_str)
        .ok_or(Failure::InvalidResponse)?;
    let (venue_index, venue) = VENUES
        .iter()
        .enumerate()
        .find(|(_, venue)| call.get("to").and_then(Value::as_str) == Some(venue.contract))
        .ok_or(Failure::InvalidResponse)?;
    let (direction, rung) = DIRECTIONS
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

pub(super) const CONTRACT: &str = "0x0000000000000000000000000000000000000003";
pub(super) const BLOCK_HASH: &str =
    "0x1111111111111111111111111111111111111111111111111111111111111111";

fn logs(request: &Value) -> RpcResult<Value> {
    if *request != swaps::filter(CONTRACT, BLOCK_HASH) {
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
            "address": CONTRACT, "blockHash": BLOCK_HASH, "blockNumber": "0x1500000",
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
