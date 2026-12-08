#![allow(clippy::indexing_slicing, clippy::unwrap_used)] // Test fixture shape is asserted by the tests.

use std::cmp::Ordering;

use glitch_engine::maker_competition::{Study, evaluate};
use glitch_num::Dec;
use serde_json::{Value, json};

const FIXTURE: &str = include_str!("fixtures/maker-competition-v1.json");

fn run(input: Value) -> Value {
    let study: Study = serde_json::from_value(input).unwrap();
    serde_json::to_value(evaluate(&study).unwrap()).unwrap()
}

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

#[test]
fn golden_sensitivity_counts_and_strict_profit_gate() {
    let report = run(fixture());
    let thin = &report["strategies"][0];
    assert_eq!(thin["levels"][0]["net_profit"], "7.75");
    assert_eq!(thin["levels"][0]["fill_count"], 4);
    assert_eq!(thin["levels"][1]["net_profit"], "-2.50");
    assert_eq!(thin["levels"][1]["fill_count"], 2);
    assert_eq!(thin["levels"][2]["net_profit"], "-2.50");
    assert_eq!(thin["levels"][2]["blocked_loss_reserve"], "2.50");
    assert_eq!(thin["levels"][2]["fill_count"], 0);
    assert_eq!(thin["stress_gate_passed"], false);
    assert_eq!(report["strategies"][1]["levels"][2]["fill_count"], 1);
    assert_eq!(report["strategies"][1]["stress_gate_passed"], true);
    assert_eq!(report["live_eligible"], false);

    let mut input = fixture();
    input["strategies"][1]["opportunities"][0]["net_if_filled"] = json!("0");
    assert_eq!(
        run(input.clone())["strategies"][1]["stress_gate_passed"],
        false
    );
    input["model"]["require_positive_at_full_stress"] = json!(false);
    assert_eq!(
        run(input)["strategies"][1]["stress_gate_passed"],
        Value::Null
    );
}

#[test]
fn monotone_for_many_seeds_and_losses_only() {
    for net in ["10.25", "-10.25"] {
        for seed in 0..64 {
            let mut input = fixture();
            input["model"]["seed"] = json!(seed);
            input["strategies"][0]["opportunities"][0]["net_if_filled"] = json!(net);
            let report = run(input);
            let levels = report["strategies"][0]["levels"].as_array().unwrap();
            for pair in levels.windows(2) {
                let [less, more] = pair else { unreachable!() };
                let money = |row: &Value| Dec::parse(row["net_profit"].as_str().unwrap()).unwrap();
                assert_ne!(money(more).compare(&money(less)), Ordering::Greater);
                assert!(more["fill_count"].as_u64() <= less["fill_count"].as_u64());
            }
        }
    }
}

#[test]
fn seed_is_reproducible_order_independent_and_affects_half_stress() {
    let input = fixture();
    let expected = run(input.clone());
    assert_eq!(run(input.clone()), expected);
    let mut reversed = input.clone();
    reversed["strategies"][0]["opportunities"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(run(reversed), expected);
    assert!((0..32).any(|seed| {
        let mut changed = input.clone();
        changed["model"]["seed"] = json!(seed);
        run(changed)["strategies"][0]["levels"][1] != expected["strategies"][0]["levels"][1]
    }));

    let mut no_arrivals = input;
    no_arrivals["model"]["arrival_rate_ppm_per_second"] = json!(0);
    let report = run(no_arrivals);
    assert_eq!(report["strategies"][0]["levels"][2]["fill_count"], 4);
}

#[test]
fn rejects_ambiguous_or_invalid_declarations() {
    let mut input = fixture();
    input["model"]["arrival_rate_ppm_per_second"] = json!(1000001);
    let study = serde_json::from_value(input).unwrap();
    assert!(evaluate(&study).is_err());

    let mut input = fixture();
    input["strategies"][0]["opportunities"][1]["id"] = json!("winning-episode");
    let study = serde_json::from_value(input).unwrap();
    assert!(evaluate(&study).is_err());

    let mut input = fixture();
    input["strategies"][0]["opportunities"][0]["order_lots"] = json!(0);
    let study = serde_json::from_value(input).unwrap();
    assert!(evaluate(&study).is_err());

    let mut input = fixture();
    input["model"]["unknown"] = json!(true);
    assert!(serde_json::from_value::<Study>(input).is_err());
}
