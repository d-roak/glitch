#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_engine::contract::EngineResult;
use glitch_stats::metrics::{MetricContext, MetricRegistry, ProviderSpec};

fn report() -> EngineResult {
    EngineResult::from_json(br#"{
        "spec":{"engine":"candle_perp_v1","costs":{"fee_bps_taker":"10",
            "slippage_bps":"2","funding_policy":"credit_and_debit","taker_delay_ms":0,
            "regime_tag":"fee-v1"},"terminal_policy":"last_covered_open_after_boundary_funding_no_new_entry",
            "reconciliation_tolerance":"0","seed":null},
        "ledger":{"equity":[{"effective_ms":0,"equity":"100"},{"effective_ms":10,"equity":"90"},
            {"effective_ms":20,"equity":"110"}],"events":[
            {"kind":"funding","event":{"instrument":"BTC","time":{"source_ms":10,
                "received_ms":10,"decision_ms":10,"effective_ms":10},"paid":"-1","regime_tag":"fee-v1"}},
            {"kind":"fill","event":{"instrument":"BTC","time":{"source_ms":10,"received_ms":10,
                "decision_ms":10,"effective_ms":20},"side":"sell","price":"25","quantity":"2",
                "fee":"2","pnl":"11","liquidity":"taker","source":"candle_open",
                "depth_id":null,"regime_tag":"fee-v1"}}],"censored_positions":[]},
        "reconciliation":{"tolerance":"0","equity_change":"10","ledger_change":"10"}
    }"#).unwrap()
}

#[test]
fn attributes_signed_costs_and_preserves_equity_periods() {
    let registry = MetricRegistry::baseline();
    let result = registry
        .compute(
            &registry.specs(),
            &report(),
            &MetricContext {
                equity_unit: "USDC",
            },
        )
        .unwrap();
    let metric = |name| {
        result
            .metrics
            .iter()
            .find(|row| row.metric.name == name)
            .unwrap()
    };
    assert_eq!(metric("pnl_net").metric.value, "10");
    assert_eq!(metric("pnl_before_fees_and_funding").metric.value, "11");
    assert_eq!(metric("fees").metric.value, "2");
    assert_eq!(metric("funding_paid").metric.value, "-1");
    assert_eq!(metric("slippage_cost").metric.value, "unavailable");
    assert_eq!(metric("max_drawdown").metric.value, "-0.1");
    assert_eq!(metric("max_drawdown").provider.name, "drawdown_bar_close");
    assert_eq!(metric("max_drawdown").provider.version, 1);
    assert_eq!(metric("executed_turnover").metric.value, "50");
    let [first, second] = result.period_returns.as_slice() else {
        unreachable!()
    };
    assert_eq!(
        (first.start_ms, first.end_ms, first.value.as_deref()),
        (0, 10, Some("-0.1"))
    );
    assert_eq!(
        second.value.as_deref(),
        Some("0.2222222222222222222222222222")
    );
}

#[test]
fn rejects_unknown_duplicate_and_wrong_version_providers() {
    let registry = MetricRegistry::baseline();
    let good = ProviderSpec {
        name: "pnl_net".into(),
        version: 1,
    };
    for bad in [
        vec![ProviderSpec {
            name: "unknown".into(),
            version: 1,
        }],
        vec![ProviderSpec {
            name: "pnl_net".into(),
            version: 2,
        }],
        vec![good.clone(), good],
    ] {
        assert!(
            registry
                .compute(
                    &bad,
                    &report(),
                    &MetricContext {
                        equity_unit: "USDC"
                    }
                )
                .is_err()
        );
    }
    assert!(
        serde_json::from_str::<ProviderSpec>(r#"{"name":"pnl_net","version":1,"extra":false}"#)
            .is_err()
    );
}

#[test]
fn candle_return_and_drawdown_match_frozen_python_vectors() {
    use glitch_num::{Dec, py_context::PyContext};
    use serde_json::{Value, json};

    let vectors: Value = serde_json::from_str(include_str!(
        "../../../provenance/statistics_parity_v1.json"
    ))
    .unwrap();
    let dec = |value: &Value| Dec::parse(value.as_str().unwrap()).unwrap();
    let registry = MetricRegistry::baseline();
    let template = serde_json::to_value(report()).unwrap();
    for (name, case) in vectors["trades"].as_object().unwrap() {
        let paper = &case["input"]["paper_result"];
        let points = paper["equity"].as_array().unwrap();
        let initial = dec(points.first().unwrap());
        let final_equity = dec(points.last().unwrap());
        let net = final_equity.checked_sub(&initial).unwrap();
        let mut engine = template.clone();
        let mut events = Vec::new();
        let context = PyContext::default28();
        let mut entry = None;
        for trade in paper["trades"].as_array().unwrap() {
            let at = trade["timestamp_ms"].as_u64().unwrap();
            let price = dec(&trade["price"]);
            let pnl = if let Some((entry_price, is_long)) = entry.take() {
                let difference = if is_long {
                    price.checked_sub(&entry_price).unwrap()
                } else {
                    entry_price.checked_sub(&price).unwrap()
                };
                context.mul(&difference, &dec(&trade["quantity"])).unwrap()
            } else {
                entry = Some((price, trade["side"] == "buy"));
                Dec::parse("0").unwrap()
            };
            let mut fill = template["ledger"]["events"][1].clone();
            fill["event"]["time"] = json!({
                "source_ms": at, "received_ms": at, "decision_ms": at, "effective_ms": at
            });
            for field in ["side", "price", "quantity", "fee"] {
                fill["event"][field] = trade[field].clone();
            }
            fill["event"]["pnl"] = json!(pnl.to_canonical_string());
            events.push(fill);
        }

        // This provider consumes funding totals. The reference already applies the
        // candle-time funding policy and exposes the total independently of fills.
        let final_ms = (points.len() - 1) * 3_600_000;
        let mut funding = template["ledger"]["events"][0].clone();
        funding["event"]["time"] = json!({
            "source_ms": final_ms, "received_ms": final_ms, "decision_ms": final_ms, "effective_ms": final_ms
        });
        funding["event"]["paid"] = paper["funding_paid"].clone();
        events.push(funding);
        engine["ledger"]["events"] = json!(events);
        engine["ledger"]["equity"] = json!(
            points
                .iter()
                .enumerate()
                .map(|(i, point)| { json!({"effective_ms": i * 3_600_000, "equity": point}) })
                .collect::<Vec<_>>()
        );
        engine["reconciliation"] = json!({
            "tolerance": "0", "equity_change": net.to_canonical_string(),
            "ledger_change": events.iter().fold(Dec::parse("0").unwrap(), |sum, event| {
                if event["kind"] == "fill" {
                    sum.checked_add(&dec(&event["event"]["pnl"])).unwrap()
                        .checked_sub(&dec(&event["event"]["fee"])).unwrap()
                } else {
                    sum.checked_sub(&dec(&event["event"]["paid"])).unwrap()
                }
            }).to_canonical_string()
        });
        let result = EngineResult::from_json(&serde_json::to_vec(&engine).unwrap()).unwrap();
        let report = registry
            .compute(
                &registry.specs(),
                &result,
                &MetricContext {
                    equity_unit: "USDC",
                },
            )
            .unwrap();
        for (metric, expected) in [
            ("total_return", "total_return"),
            ("max_drawdown", "max_drawdown"),
            ("fees", "fees_usdc"),
            ("funding_paid", "funding_paid_usdc"),
        ] {
            let row = report
                .metrics
                .iter()
                .find(|row| row.metric.name == metric)
                .unwrap();
            let expected = paper.get(expected).unwrap_or(&case["expected"][expected]);
            assert!(
                Dec::parse(&row.metric.value)
                    .unwrap()
                    .compare(&dec(expected))
                    .is_eq(),
                "{name}: {metric}"
            );
        }
    }
}
