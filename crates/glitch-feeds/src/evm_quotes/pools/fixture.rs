#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;

use num_bigint::BigUint;
use serde_json::{Value, json};

use super::{
    EXACT_INPUT, EXACT_OUTPUT, FACTORY, FEE, LIQUIDITY, Pool, Protocol, QUOTER_V2, RESERVES, SLOT0,
    TOKEN0, TOKEN1, V2_SWAP, V3_SWAP,
};
use crate::evm_quotes::{ETH, Failure, RpcResult, USDC};

pub(crate) const V2: &str = "0xb4e16d0168e52d35cacd2c6185b44281ec28c9dc";
pub(crate) const V3: &str = "0x88e6a0c2ddd26feeb64f039a2c41296fcb3f5640";
pub(crate) const RESERVES_USDC: u128 = 7_810_623_836_999;
pub(crate) const RESERVES_WETH: u128 = 5_384_511_447_158_559_169_888;
pub(crate) const SQRT_PRICE: u128 = 2_080_358_512_408_998_836_839_532_278_319_941;

pub(crate) fn v2_pool() -> Pool {
    Pool::new("uniswap-v2", Protocol::UniswapV2, V2, "WETH/USDC", None).unwrap()
}

pub(crate) fn v3_pool() -> Pool {
    Pool::new(
        "uniswap-v3-5bps",
        Protocol::UniswapV3,
        V3,
        "WETH/USDC",
        Some(500),
    )
    .unwrap()
}

pub(crate) fn hash(seed: u64) -> String {
    format!("0x{seed:064x}")
}

pub(crate) fn encode(words: &[BigUint]) -> String {
    let mut data = String::from("0x");
    for word in words {
        data.push_str(&format!("{word:064x}"));
    }
    data
}

pub(crate) fn signed(value: i128) -> BigUint {
    if value < 0 {
        (BigUint::from(1u8) << 256usize) - BigUint::from(value.unsigned_abs())
    } else {
        BigUint::from(value.unsigned_abs())
    }
}

pub(crate) type Logs = BTreeMap<(String, String), Vec<(u64, Vec<BigUint>)>>;

pub(crate) struct Chain {
    pub(crate) chain_id: u64,
    pub(crate) tip: u64,
    pub(crate) blocks: BTreeMap<u64, (String, String, u64)>,
    pub(crate) factory: &'static str,
    pub(crate) reverts: Vec<u128>,
    pub(crate) logs: Logs,
    pub(crate) calls: usize,
}

impl Chain {
    pub(crate) fn linked(first: u64, last: u64) -> Self {
        let mut chain = Self {
            chain_id: 1,
            tip: last,
            blocks: BTreeMap::new(),
            factory: "0x1f98431c8ad98523631ae4a59f267346ea31f984",
            reverts: Vec::new(),
            logs: BTreeMap::new(),
            calls: 0,
        };
        for number in first..=last {
            chain.add(number, hash(number), hash(number - 1));
        }
        chain
    }

    pub(crate) fn add(&mut self, number: u64, hash: String, parent: String) {
        drop(
            self.blocks
                .insert(number, (hash, parent, 1_767_225_600 + number * 12)),
        );
    }

    pub(crate) fn rpc(&mut self, request: Value) -> RpcResult<Value> {
        self.calls += 1;
        let params = request["params"].as_array().cloned().unwrap_or_default();
        let known = |hash: &Value| {
            self.blocks
                .values()
                .any(|(known, ..)| *hash == json!(known))
        };
        let result = match (request["method"].as_str().unwrap(), params.as_slice()) {
            ("eth_chainId", []) => json!(format!("0x{:x}", self.chain_id)),
            ("eth_blockNumber", []) => json!(format!("0x{:x}", self.tip)),
            ("eth_getBlockByNumber", [number, flag]) if *flag == json!(false) => {
                let number =
                    u64::from_str_radix(number.as_str().unwrap().trim_start_matches("0x"), 16)
                        .unwrap();
                let (hash, parent, time) =
                    self.blocks.get(&number).ok_or(Failure::InvalidResponse)?;
                json!({"number": format!("0x{number:x}"), "hash": hash, "parentHash": parent,
                    "timestamp": format!("0x{time:x}")})
            }
            ("eth_call", [call, block]) if known(&block["blockHash"]) => {
                match self.call(call["to"].as_str().unwrap(), call["data"].as_str().unwrap()) {
                    Some(data) => json!(data),
                    None => {
                        return Ok(json!({"jsonrpc": "2.0", "id": 1,
                            "error": {"code": 3, "message": "execution reverted"}}));
                    }
                }
            }
            ("eth_getLogs", [filter]) => {
                let (address, block) = (
                    filter["address"].as_str().unwrap(),
                    filter["blockHash"].as_str().unwrap(),
                );
                let topic = if address == V3 { V3_SWAP } else { V2_SWAP };
                assert_eq!(filter["topics"], json!([topic]));
                let number = self
                    .blocks
                    .iter()
                    .find(|(_, (hash, ..))| hash == block)
                    .map(|(number, _)| *number)
                    .unwrap();
                let logs = self
                    .logs
                    .get(&(address.to_owned(), block.to_owned()))
                    .cloned()
                    .unwrap_or_default();
                json!(logs.into_iter().map(|(index, words)| json!({
                    "address": address, "blockHash": block, "blockNumber": format!("0x{number:x}"),
                    "logIndex": format!("0x{index:x}"), "removed": false,
                    "transactionHash": hash(index + 1000), "data": encode(&words),
                    "topics": [topic, hash(1), hash(2)],
                })).collect::<Vec<_>>())
            }
            _ => return Err(Failure::InvalidResponse),
        };
        Ok(json!({"jsonrpc": "2.0", "id": 1, "result": result}))
    }

    fn call(&self, to: &str, data: &str) -> Option<String> {
        let address = |value: &str| {
            BigUint::parse_bytes(value.trim_start_matches("0x").as_bytes(), 16).unwrap()
        };
        let words = match (to, data) {
            (QUOTER_V2, _) => return self.quote(data),
            (_, FACTORY) if to == V2 => vec![address("0x5c69bee701ef814a2b6a3edd4b1652cb9cc5aa6f")],
            (_, FACTORY) => vec![address(self.factory)],
            (_, TOKEN0) => vec![address(USDC)],
            (_, TOKEN1) => vec![address(ETH)],
            (V3, FEE) => vec![BigUint::from(500u32)],
            (V2, RESERVES) => vec![
                RESERVES_USDC.into(),
                RESERVES_WETH.into(),
                1_796_993_759u32.into(),
            ],
            (V3, SLOT0) => {
                let mut slot0 = vec![BigUint::from(SQRT_PRICE)];
                slot0.extend([198_000u32, 0, 1, 1, 0, 1].map(BigUint::from));
                slot0
            }
            (V3, LIQUIDITY) => vec![1_406_246_812_382_351_347u128.into()],
            _ => panic!("unexpected call {to} {data}"),
        };
        Some(encode(&words))
    }

    fn quote(&self, data: &str) -> Option<String> {
        let hex = data.strip_prefix("0x").unwrap();
        let (selector, words) = hex.split_at(8);
        let amount = u128::from_str_radix(&words[128..192], 16).unwrap();
        let linear = amount * 1450 / 10u128.pow(12);
        let curve = (amount / 10u128.pow(16)).pow(2) / 10;
        let quoted = match selector {
            EXACT_INPUT => linear - curve,
            EXACT_OUTPUT if self.reverts.contains(&amount) => return None,
            EXACT_OUTPUT => linear + curve + 1,
            _ => panic!("unexpected quoter selector {selector}"),
        };
        Some(encode(&[
            quoted.into(),
            SQRT_PRICE.into(),
            1u8.into(),
            80_000u32.into(),
        ]))
    }
}
