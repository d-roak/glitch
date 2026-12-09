use std::{collections::HashSet, path::Path};

use serde::Deserialize;

use super::{
    Abi, Failure, QUOTE_COST_LABEL, RpcResult, SWAP_COST_LABEL, Value, Venue, json, read_config,
    rpc::Transport, sample, swaps,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ladder {
    base_token: String,
    quote_token: String,
    base_inputs: Vec<String>,
    quote_inputs: Vec<String>,
    venues: Vec<ConfiguredVenue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfiguredVenue {
    id: String,
    quoter: String,
    abi: QuoteAbi,
    fee_pips: u32,
    swaps: Option<SwapConfig>,
}

#[derive(Deserialize)]
enum QuoteAbi {
    #[serde(rename = "quoter_v2")]
    QuoterV2,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SwapConfig {
    v3_pool: String,
    token0_is_base: bool,
}

impl Ladder {
    fn venues(&self, transport: &Transport) -> RpcResult<Vec<Venue<'_>>> {
        let mut ids = HashSet::new();
        self.venues
            .iter()
            .map(|venue| {
                if venue.id.is_empty()
                    || venue.id.len() > 64
                    || !venue
                        .id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    || !ids.insert(&venue.id)
                    || !transport.allows_contract(&venue.quoter)
                    || venue
                        .swaps
                        .as_ref()
                        .is_some_and(|source| !transport.allows_contract(&source.v3_pool))
                {
                    return Err(Failure::InvalidConfiguration);
                }
                let abi = match venue.abi {
                    QuoteAbi::QuoterV2 => Abi::QuoterV2 {
                        fee_pips: venue.fee_pips,
                    },
                };
                Ok(Venue {
                    id: &venue.id,
                    contract: &venue.quoter,
                    abi,
                    swaps: venue.swaps.as_ref().map(|source| {
                        let (token0, token1) = if source.token0_is_base {
                            (&self.base_token, &self.quote_token)
                        } else {
                            (&self.quote_token, &self.base_token)
                        };
                        swaps::Source::V3Swap {
                            contract: &source.v3_pool,
                            token0,
                            token1,
                        }
                    }),
                })
            })
            .collect()
    }
}

fn atomic_amounts(raw: &[String]) -> RpcResult<Vec<u128>> {
    raw.iter()
        .map(|amount| {
            if amount.starts_with('0') || !amount.bytes().all(|c| c.is_ascii_digit()) {
                return Err(Failure::InvalidConfiguration);
            }
            amount.parse().map_err(|_| Failure::InvalidConfiguration)
        })
        .collect()
}

pub(crate) fn sample_rpc(rpc_path: &Path, ladder_path: &Path) -> crate::Result<Value> {
    let rpc = read_config(rpc_path)?;
    let ladder = read_config(ladder_path)?;
    run(&rpc, &ladder).map_err(|reason| format!("pAMM sampling failed: {reason:?}").into())
}

fn run(rpc: &str, ladder: &str) -> RpcResult<Value> {
    let mut transport = Transport::parse(rpc)?;
    let ladder: Ladder = toml::from_str(ladder).map_err(|_| Failure::InvalidConfiguration)?;
    let venues = ladder.venues(&transport)?;
    let chain_id = transport.chain_id;
    observe(&ladder, &venues, chain_id, &mut |request| {
        transport.request(request)
    })
}

fn observe(
    ladder: &Ladder,
    venues: &[Venue<'_>],
    chain_id: u64,
    rpc: &mut impl FnMut(Value) -> RpcResult<Value>,
) -> RpcResult<Value> {
    let base_inputs = atomic_amounts(&ladder.base_inputs)?;
    let quote_inputs = atomic_amounts(&ladder.quote_inputs)?;
    let batch = sample(
        rpc,
        chain_id,
        venues,
        [
            (&ladder.base_token, &ladder.quote_token, &base_inputs),
            (&ladder.quote_token, &ladder.base_token, &quote_inputs),
        ],
    )?;
    Ok(json!({
        "observation": batch,
        "cost_labels": {
            "quote_gas": QUOTE_COST_LABEL,
            "quote_fee": "Configured fee pips are a quoter ABI argument. Fee amounts are not independently measured.",
            "swaps": SWAP_COST_LABEL,
        }
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::evm_quotes::{ETH, MOCK_DIRECTIONS, MOCK_VENUES, USDC, mock_rpc};

    fn configs() -> (String, String) {
        let [first, _] = MOCK_VENUES;
        let target = first.contract;
        let pool = swaps::MOCK_CONTRACT;
        let rpc = format!(
            r#"
chain_id = 1
endpoint = "https://example.com/fixture"
contracts = ["{target}", "{pool}"]
"#
        );
        let amounts = MOCK_DIRECTIONS
            .map(|(_, _, amounts)| amounts.iter().map(u128::to_string).collect::<Vec<_>>());
        let [base, quote] = amounts;
        let ladder = format!(
            r#"
base_token = "{ETH}"
quote_token = "{USDC}"
base_inputs = {base:?}
quote_inputs = {quote:?}

[[venues]]
id = "test-venue"
quoter = "{target}"
abi = "quoter_v2"
fee_pips = 500

[venues.swaps]
v3_pool = "{pool}"
token0_is_base = false
"#
        );
        (rpc, ladder)
    }

    #[test]
    fn operator_configuration_drives_wire_fixtures() {
        let (rpc, ladder) = configs();
        let transport = Transport::parse(&rpc).unwrap();
        let ladder: Ladder = toml::from_str(&ladder).unwrap();
        let venues = ladder.venues(&transport).unwrap();
        let report = observe(&ladder, &venues, transport.chain_id, &mut mock_rpc).unwrap();
        let batch = report.get("observation").unwrap();
        assert_eq!(
            batch.get("block_hash"),
            Some(&json!(swaps::MOCK_BLOCK_HASH))
        );
        let samples = batch.get("samples").and_then(Value::as_array).unwrap();
        assert_eq!(samples.len(), 6);
        assert_eq!(
            batch.pointer("/samples/0/venue"),
            Some(&json!("test-venue"))
        );
        assert_eq!(
            batch.pointer("/samples/0/sample/status"),
            Some(&json!("quoted"))
        );
        assert_eq!(batch.pointer("/samples/3/token_in"), Some(&json!(USDC)));
        assert_eq!(
            batch.pointer("/swap_logs/0/status"),
            Some(&json!("observed"))
        );
        assert_eq!(
            batch.pointer("/swap_logs/0/block_hash"),
            batch.get("block_hash")
        );
        assert!(
            report
                .pointer("/cost_labels/quote_gas")
                .is_some_and(Value::is_string)
        );
        assert!(!report.to_string().contains("example.com"));
    }

    #[test]
    fn bad_configuration_fails_before_network() {
        let [first, second] = MOCK_VENUES;
        let (rpc, ladder) = configs();
        for invalid in [
            ladder.replace("quoter_v2", "arbitrary_selector"),
            ladder.replace(first.contract, second.contract),
            ladder.replace(swaps::MOCK_CONTRACT, second.contract),
            ladder.replace("fee_pips = 500", "fee_pips = 1000000"),
            ladder.replace("fee_pips = 500", "fee_pips = 500\nextra = true"),
            ladder.replace("100000000000000000", "0"),
        ] {
            assert_eq!(run(&rpc, &invalid), Err(Failure::InvalidConfiguration));
        }
    }
}
