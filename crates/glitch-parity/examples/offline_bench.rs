//! Release-mode offline benchmark fixtures.

#![allow(
    clippy::unwrap_used,
    reason = "invalid committed fixtures should fail the benchmark"
)]

use std::hint::black_box;
use std::time::Instant;

use glitch_canon::{Jcs, Strict, sha256_hex};
use glitch_engine::hourly_paper::{Bar, Config, Funding, Replay, simulate};
use glitch_exec_pm::{Direction, Limits, Order, prepare_order};
use glitch_num::{Dec, RoundingMode};
use glitch_polymarket::{Book, Decimal, Level, Market, MarketSpec, Side};
use glitch_stats::validation::{Config as SplitConfig, Interval, plan};
use serde_json::json;

const SAMPLES: usize = 9;
const HOUR_MS: u64 = 3_600_000;
const WORKLOADS: [&str; 5] = [
    "canonical-json",
    "decimal-rounding",
    "hourly-replay",
    "paper-fok",
    "purged-splits",
];

fn main() -> Result<(), &'static str> {
    let argument = std::env::args().nth(1);
    let selected = match argument.as_deref() {
        None => &WORKLOADS[..],
        Some(name) => WORKLOADS
            .iter()
            .find(|workload| **workload == name)
            .map(std::slice::from_ref)
            .ok_or("choose canonical-json, decimal-rounding, hourly-replay, paper-fok or purged-splits")?,
    };
    for workload in selected {
        match *workload {
            "canonical-json" => canonical_json(),
            "decimal-rounding" => decimal_rounding(),
            "hourly-replay" => hourly_replay(),
            "paper-fok" => paper_fok(),
            "purged-splits" => purged_splits(),
            _ => return Err("unknown workload"),
        }
    }
    Ok(())
}

fn measure<T>(
    workload: &str,
    iterations: u32,
    run: impl Fn() -> T,
    fingerprint: impl Fn(T) -> String,
) {
    let digest = fingerprint(run());
    let mut samples = [0; SAMPLES];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..iterations {
            black_box(run());
        }
        *sample = start.elapsed().as_nanos();
    }
    let mut sorted = samples;
    sorted.sort_unstable();
    println!(
        "{}",
        json!({
            "workload": workload,
            "iterations_per_sample": iterations,
            "samples_ns": samples,
            "median_ns": sorted.get(SAMPLES / 2),
            "output_sha256": digest,
        })
    );
}

fn canonical_json() {
    let fixture = include_bytes!(
        "../../../golden/data/0001-65eb6e9404b993d62dbdffabf15d642121a9911252ce5820179000ee91535519.json"
    );
    measure(
        "canonical-json",
        32,
        || Jcs::encode(&Strict::value(black_box(fixture)).unwrap()).unwrap(),
        |encoded| sha256_hex(encoded.as_bytes()),
    );
}

fn decimal_rounding() {
    let inputs: Vec<_> = (1..=4_096)
        .map(|index| format!("{}e-4", index * 29))
        .collect();
    let multiplier = Dec::parse("1.234567890123").unwrap();
    measure(
        "decimal-rounding",
        32,
        || {
            black_box(&inputs)
                .iter()
                .map(|value| {
                    Dec::parse(value)
                        .unwrap()
                        .mul_round(&multiplier, 6, RoundingMode::Floor)
                        .unwrap()
                })
                .collect::<Vec<_>>()
        },
        |amounts| json_digest(&decimal_texts(&amounts)),
    );
}

fn hourly_replay() {
    let flat = Dec::parse("100.01").unwrap();
    let low = Dec::parse("99").unwrap();
    let high = Dec::parse("101").unwrap();
    let rate = Dec::parse("0.00001").unwrap();
    let bars: Vec<_> = (0..2_400)
        .map(|index| Bar {
            start_ms: index * HOUR_MS,
            open: flat,
            high,
            low,
            close: flat,
        })
        .collect();
    let events: Vec<_> = bars
        .iter()
        .map(|bar| Funding {
            time_ms: bar.start_ms,
            rate,
        })
        .collect();
    let signals: Vec<i8> = (0..bars.len())
        .map(|index| if index / 12 % 2 == 0 { 1 } else { -1 })
        .collect();
    let config = Config {
        initial_cash: Dec::parse("100").unwrap(),
        exposure: Dec::parse("0.25").unwrap(),
        min_notional: Dec::parse("10").unwrap(),
        size_decimals: 3,
        fee_bps: Dec::parse("4.5").unwrap(),
        slippage_bps: Dec::parse("2").unwrap(),
        credit_funding: true,
    };
    measure(
        "hourly-replay",
        8,
        || simulate(black_box(&bars), &events, &signals, config).unwrap(),
        replay_digest,
    );
}

fn paper_fok() {
    let market = Market::new(MarketSpec {
        asset: "BTC".into(),
        condition_id: format!("0x{}", "a".repeat(64)),
        up_token: "123".into(),
        down_token: "456".into(),
        start_ms: 0,
        end_ms: 300_000,
        strike: decimal("100000"),
        oracle: "chainlink_twap60".into(),
        twap_seconds: 60,
        rule_hash: "b".repeat(64),
        tick_size: decimal("0.001"),
        min_shares: decimal("1"),
        fee_rate: decimal("0.07"),
        fee_exponent: 1,
        up_inclusive: true,
    })
    .unwrap();
    let now = 10_000;
    let book = Book::new(
        market.spec().condition_id.clone(),
        "123".into(),
        now,
        now,
        vec![Level::new(decimal("0.49"), decimal("20")).unwrap()],
        vec![
            Level::new(decimal("0.50"), decimal("1")).unwrap(),
            Level::new(decimal("0.51"), decimal("20")).unwrap(),
        ],
    )
    .unwrap();
    let limits = Limits {
        max_order_cash: decimal("20"),
        max_total_position_shares: decimal("20"),
        max_fee_rate: decimal("0.09"),
        max_age_ms: 2_000,
        minimum_remaining_ms: 30_000,
    };
    let orders: Vec<_> = (100..612)
        .map(|size| Order {
            client_id: "offline_bench",
            outcome: Side::Up,
            direction: Direction::Buy,
            shares: decimal(&format!("{size}e-2")),
            limit_price: decimal("0.51"),
        })
        .collect();
    measure(
        "paper-fok",
        32,
        || {
            black_box(&orders)
                .iter()
                .map(|order| prepare_order(&market, &book, *order, limits, now).unwrap())
                .collect::<Vec<_>>()
        },
        |prepared| {
            let reserves: Vec<_> = prepared
                .iter()
                .map(|order| {
                    (
                        order.fee_reserve().to_string(),
                        order.cash_reserve().to_string(),
                    )
                })
                .collect();
            json_digest(&reserves)
        },
    );
}

fn purged_splits() {
    let labels: Vec<_> = (0..24_000)
        .map(|index| {
            let start_ms = index * 1_000;
            Interval {
                start_ms,
                end_ms: start_ms + (index * 13) % 3_001,
            }
        })
        .collect();
    let config = SplitConfig {
        groups: 8,
        test_groups: 3,
        initial_train_groups: 4,
        embargo_ms: 3_000,
        max_label_horizon_ms: 3_000,
    };
    measure(
        "purged-splits",
        8,
        || plan(config, black_box(&labels)).unwrap(),
        |splits| json_digest(&splits),
    );
}

fn decimal(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn decimal_texts(values: &[Dec]) -> Vec<String> {
    values.iter().map(Dec::to_canonical_string).collect()
}

fn json_digest(value: &impl serde::Serialize) -> String {
    sha256_hex(&serde_json::to_vec(value).unwrap())
}

fn replay_digest(replay: Replay) -> String {
    let fills: Vec<_> = replay
        .fills
        .iter()
        .map(|fill| {
            json!({
                "time_ms": fill.time_ms,
                "direction": fill.direction,
                "quantity": fill.quantity.to_canonical_string(),
                "price": fill.price.to_canonical_string(),
                "fee": fill.fee.to_canonical_string(),
                "reduce_only": fill.reduce_only,
            })
        })
        .collect();
    json_digest(&json!({
        "equity": decimal_texts(&replay.equity),
        "fills": fills,
        "funding_paid": replay.funding_paid.to_canonical_string(),
        "skipped_entries": replay.skipped_entries,
        "closed_pnl": decimal_texts(&replay.closed_pnl),
    }))
}
