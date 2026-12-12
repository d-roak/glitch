#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use super::{
    fixture::{self, ETH, USDC},
    *,
};

#[test]
fn simulations_and_logs_use_the_same_block_hash() {
    let mut calls = 0;
    let batch = sample(
        &mut |request| {
            match request["method"].as_str() {
                Some("eth_call") => {
                    calls += 1;
                    assert_eq!(
                        request["params"][1],
                        json!({"blockHash": fixture::BLOCK_HASH, "requireCanonical": true})
                    );
                }
                Some("eth_getLogs") => {
                    assert_eq!(request["params"][0]["blockHash"], fixture::BLOCK_HASH);
                }
                _ => {}
            }
            fixture::rpc(request)
        },
        1,
        &fixture::VENUES,
        fixture::DIRECTIONS,
    )
    .unwrap();
    assert_eq!(calls, 12);
    let body = json!(batch);
    assert_eq!(body["block_hash"], fixture::BLOCK_HASH);
    assert_eq!(
        body["samples"][0]["sample"]["quote"]["estimated_base_fee_wei"],
        "1640000000000000"
    );
}

#[test]
fn missing_block_hash_stops_before_sampling() {
    assert!(matches!(
        sample(
            &mut |request| {
                assert_ne!(request["method"], "eth_call");
                assert_ne!(request["method"], "eth_getLogs");
                let mut reply = fixture::rpc(request.clone())?;
                if request["method"] == "eth_getBlockByNumber" {
                    reply["result"]["hash"] = Value::Null;
                }
                Ok(reply)
            },
            1,
            &fixture::VENUES,
            fixture::DIRECTIONS,
        ),
        Err(Failure::InvalidResponse)
    ));
}

#[test]
fn rate_limit_stops_transport_and_preserves_ladder() {
    let mut calls = 0;
    let result = sample(
        &mut |request| {
            calls += 1;
            if calls == 5 {
                return Err(Failure::RateLimited);
            }
            fixture::rpc(request)
        },
        1,
        &fixture::VENUES,
        fixture::DIRECTIONS,
    )
    .unwrap();
    assert_eq!(calls, 5);
    let body = json!(result);
    assert_eq!(body["swap_logs"][0]["reason"], "rate_limited");
    let rows = body["samples"].as_array().unwrap();
    assert_eq!(rows[0]["sample"]["status"], "quoted");
    for row in &rows[1..] {
        assert_eq!(row["sample"]["reason"], "rate_limited");
    }
}

#[test]
fn rejects_mismatched_chain_and_malformed_wire_responses() {
    assert!(matches!(
        sample(&mut fixture::rpc, 2, &fixture::VENUES, fixture::DIRECTIONS),
        Err(Failure::InvalidConfiguration)
    ));
    assert_eq!(
        read(
            &mut |_| Ok(json!({"jsonrpc":"2.0","id":2,"result":"0x1"})),
            Read::ChainId,
            json!([])
        ),
        Err(Failure::InvalidResponse)
    );
    assert_eq!(
        reply_quote(&json!("0x01"), None),
        Err(Failure::InvalidResponse)
    );
    let noncanonical_padding = format!("0x{}{}{}", "f".repeat(64), "f".repeat(64), "0".repeat(128));
    assert_eq!(
        reply_quote(&json!(noncanonical_padding), None),
        Err(Failure::InvalidResponse)
    );
    let full_width = format!("0x{}{}{:064x}", "f".repeat(64), "0".repeat(128), 82_000);
    assert_eq!(
        reply_quote(&json!(full_width), None).unwrap().amount_out,
        format!("0x{}", "f".repeat(64))
    );
    let quote = reply_quote(&json!(full_width), None).unwrap();
    assert_eq!(quote.estimated_base_fee_wei, None);
    assert_eq!(quote.quoter_gas_units, "0x14050");
}

#[test]
fn encodes_exact_input_tuple_in_abi_order() {
    let data = calldata(Abi::QuoterV2 { fee_pips: 500 }, ETH, USDC, 1000).unwrap();
    assert_eq!(
        data,
        concat!(
            "0xc6a5026a",
            "000000000000000000000000c02aaa39b223fe8d0a0e5c4f27ead9083c756cc2",
            "000000000000000000000000a0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
            "00000000000000000000000000000000000000000000000000000000000003e8",
            "00000000000000000000000000000000000000000000000000000000000001f4",
            "0000000000000000000000000000000000000000000000000000000000000000",
        )
    );
}

#[test]
fn swap_batch_rejects_mismatched_and_duplicate_logs() {
    for field in [
        "address",
        "blockHash",
        "blockNumber",
        "topics",
        "removed",
        "data",
        "transactionHash",
    ] {
        let batch = sample(
            &mut |request| {
                let mut reply = fixture::rpc(request.clone())?;
                if request["method"] == "eth_getLogs" {
                    reply["result"][0][field] = Value::Null;
                }
                Ok(reply)
            },
            1,
            &fixture::VENUES,
            fixture::DIRECTIONS,
        )
        .unwrap();
        let body = json!(batch);
        assert_eq!(
            body["swap_logs"][0]["reason"], "invalid_response",
            "{field}"
        );
        assert_eq!(body["samples"][0]["sample"]["status"], "quoted");
    }
    let batch = sample(
        &mut |request| {
            let mut reply = fixture::rpc(request.clone())?;
            if request["method"] == "eth_getLogs" {
                reply["result"][1] = reply["result"][0].clone();
            }
            Ok(reply)
        },
        1,
        &fixture::VENUES,
        fixture::DIRECTIONS,
    )
    .unwrap();
    let body = json!(batch);
    assert_eq!(body["swap_logs"][0]["reason"], "invalid_response");
}

#[test]
fn empty_logs_and_rate_limit_are_distinct() {
    for limited in [false, true] {
        let batch = sample(
            &mut |request| {
                if request["method"] == "eth_getLogs" {
                    return if limited {
                        Err(Failure::RateLimited)
                    } else {
                        Ok(json!({"jsonrpc": "2.0", "id": 1, "result": []}))
                    };
                }
                fixture::rpc(request)
            },
            1,
            &fixture::VENUES,
            fixture::DIRECTIONS,
        )
        .unwrap();
        let body = json!(batch);
        if limited {
            assert_eq!(body["swap_logs"][0]["reason"], "rate_limited");
        } else {
            assert_eq!(body["swap_logs"][0]["status"], "observed");
            assert_eq!(body["swap_logs"][0]["swaps"], json!([]));
        }
    }
}

#[test]
fn swap_batch_handles_full_width_deltas_and_rejects_excess_logs() {
    for oversized in [false, true] {
        let result = sample(
            &mut |request| {
                let mut reply = fixture::rpc(request.clone())?;
                if request["method"] == "eth_getLogs" {
                    let data = format!(
                        "0x7{}8{}{}",
                        "f".repeat(63),
                        "0".repeat(63),
                        "0".repeat(192)
                    );
                    reply["result"][0]["data"] = json!(data);
                    if oversized {
                        reply["result"] = json!(vec![reply["result"][0].clone(); 257]);
                    }
                }
                Ok(reply)
            },
            1,
            &fixture::VENUES,
            fixture::DIRECTIONS,
        )
        .unwrap();
        let body = json!(result);
        let batch = &body["swap_logs"][0];
        if oversized {
            assert_eq!(batch["reason"], "invalid_response");
        } else {
            assert_eq!(
                batch["swaps"][1]["amount_in"],
                "57896044618658097711785492504343953926634992332820282019728792003956564819967"
            );
            assert_eq!(
                batch["swaps"][1]["amount_out"],
                "57896044618658097711785492504343953926634992332820282019728792003956564819968"
            );
        }
    }
}
