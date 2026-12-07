use std::path::PathBuf;

use glitch_engine::solana_paper::{
    Costs, ENGINE_ID, LIVE_EXECUTION_ELIGIBLE, Outcome, ReserveObservation, Reserves, Side,
    evaluate_fill,
};
use glitch_num::Dec;
use glitch_store::ArtifactStore;
use serde::Deserialize;
use serde_json::json;

pub const USAGE: &str = "glitch-lab solana-fills <input.json> <existing-artifact-directory>";

fn decimal<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Dec, D::Error> {
    let text = String::deserialize(deserializer)?;
    Dec::parse(&text).map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    #[serde(deserialize_with = "decimal")]
    dex_fee: Dec,
    #[serde(deserialize_with = "decimal")]
    network_fee: Dec,
    #[serde(deserialize_with = "decimal")]
    priority_fee: Dec,
    #[serde(deserialize_with = "decimal")]
    tip: Dec,
    #[serde(deserialize_with = "decimal")]
    slippage_cap: Dec,
    quote_decimals: u8,
    base_decimals: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    observed_ms: u64,
    #[serde(deserialize_with = "decimal")]
    base: Dec,
    #[serde(deserialize_with = "decimal")]
    quote: Dec,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    available_ms: u64,
    reserves: Option<Sample>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    Buy,
    Sell,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    decision_ms: u64,
    side: Direction,
    #[serde(deserialize_with = "decimal")]
    gross_input: Dec,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    pool: String,
    delay_grid_ms: Vec<u64>,
    max_wait_ms: u64,
    costs: Policy,
    observations: Vec<Observation>,
    actions: Vec<Action>,
}

pub fn run(paths: &[PathBuf]) -> Result<String, Box<dyn std::error::Error>> {
    let [path, directory] = paths else {
        return Err(USAGE.into());
    };
    let bytes = std::fs::read(path)?;
    let input: Input = serde_json::from_slice(&bytes)?;
    if input.pool.trim().is_empty()
        || input.actions.is_empty()
        || input.delay_grid_ms.is_empty()
        || input
            .delay_grid_ms
            .windows(2)
            .any(|pair| matches!(pair, [a, b] if a >= b))
    {
        return Err("pool, actions and a strictly increasing delay grid are required".into());
    }
    let costs = Costs {
        dex_fee: input.costs.dex_fee,
        network_fee: input.costs.network_fee,
        priority_fee: input.costs.priority_fee,
        tip: input.costs.tip,
        slippage_cap: input.costs.slippage_cap,
        quote_decimals: input.costs.quote_decimals,
        base_decimals: input.costs.base_decimals,
    };
    let tape: Vec<_> = input
        .observations
        .into_iter()
        .map(|obs| ReserveObservation {
            available_ms: obs.available_ms,
            reserves: obs.reserves.map(|sample| Reserves {
                observed_ms: sample.observed_ms,
                base: sample.base,
                quote: sample.quote,
            }),
        })
        .collect();
    let mut outcomes = Vec::new();
    for (action_index, action) in input.actions.iter().enumerate() {
        let side = match action.side {
            Direction::Buy => Side::Buy,
            Direction::Sell => Side::Sell,
        };
        for &delay_ms in &input.delay_grid_ms {
            let outcome = evaluate_fill(
                &tape,
                action.decision_ms,
                delay_ms,
                input.max_wait_ms,
                side,
                action.gross_input,
                costs,
            )?;
            outcomes.push(match outcome {
                Outcome::Filled(fill) => json!({
                    "action_index": action_index,
                    "delay_ms": delay_ms,
                    "status": "filled",
                    "available_ms": fill.available_ms,
                    "observed_ms": fill.observed_ms,
                    "dex_fee": fill.dex_fee.to_canonical_string(),
                    "network_fee": fill.network_fee.to_canonical_string(),
                    "priority_fee": fill.priority_fee.to_canonical_string(),
                    "tip": fill.tip.to_canonical_string(),
                    "output": fill.output.to_canonical_string(),
                    "quote_cash_change": fill.quote_cash_change.to_canonical_string(),
                }),
                Outcome::Rejected {
                    reason,
                    available_ms,
                } => json!({
                    "action_index": action_index,
                    "delay_ms": delay_ms,
                    "status": "rejected",
                    "available_ms": available_ms,
                    "reason": reason,
                }),
            });
        }
    }

    let store = ArtifactStore::new(directory);
    let input_sha256 = store.put(&bytes)?;
    let report = serde_json::to_vec(&json!({
        "engine_id": ENGINE_ID,
        "live_execution_eligible": LIVE_EXECUTION_ELIGIBLE,
        "input_sha256": input_sha256,
        "pool": input.pool,
        "outcomes": outcomes,
    }))?;
    Ok(store.put(&report)?)
}
