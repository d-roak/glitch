//! End-to-end strategy-graph test: load the canonical
//! `btc_drawdown.json` fixture, parse it, validate, plan, and verify a
//! JSON re-emission still round-trips. Acts as the contract test
//! against `docs/architecture/strategy-graph.md`.

use std::path::PathBuf;

use glitch_strategy_engine::{
    Action, Engine, NodeKind, Plan, Schedule, SizeLiteral, SourceField, StrategyGraph,
};

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/btc_drawdown.json")
}

fn load_fixture() -> StrategyGraph {
    let body = std::fs::read_to_string(fixture_path()).expect("read fixture");
    serde_json::from_str(&body).expect("parse fixture")
}

#[test]
fn fixture_parses_into_typed_graph() {
    let graph = load_fixture();
    assert_eq!(graph.schema_version, "1.0.0");
    assert_eq!(graph.name, "btc-drawdown-buy");
    assert!(matches!(graph.schedule, Schedule::OnEvent));
    assert_eq!(graph.nodes.len(), 5);
    assert_eq!(graph.risk.max_leverage, Some(10));
}

#[test]
fn fixture_validates_and_plans() {
    let graph = load_fixture();
    let handle = Engine::new().load(graph).expect("engine.load");
    assert_eq!(handle.name(), "btc-drawdown-buy");

    let plan: &Plan = handle.plan();
    assert_eq!(plan.topo_order.len(), 5);

    // Action must come last; source first.
    assert_eq!(plan.topo_order.first().map(String::as_str), Some("p_btc"));
    assert_eq!(plan.topo_order.last().map(String::as_str), Some("buy"));

    // One source: BTC / price.
    assert_eq!(plan.sources.len(), 1);
    match &plan.sources[0] {
        glitch_strategy_engine::planner::SourceKey::Asset { asset, field } => {
            assert_eq!(asset, "BTC");
            assert_eq!(*field, SourceField::Price);
        }
        other => panic!("expected Asset source, got {other:?}"),
    }
}

#[test]
fn fixture_action_carries_size_and_leverage() {
    let graph = load_fixture();
    let buy = graph
        .nodes
        .iter()
        .find(|n| n.id == "buy")
        .expect("buy node");
    match &buy.kind {
        NodeKind::Action(a) => {
            assert_eq!(a.trigger, "trig");
            match &a.action {
                Action::OpenPosition {
                    size,
                    leverage,
                    asset,
                    ..
                } => {
                    assert_eq!(asset, "BTC");
                    assert_eq!(*leverage, Some(10));
                    assert!(matches!(size, SizeLiteral::PctPortfolio(_)));
                }
                other => panic!("expected open_position, got {other:?}"),
            }
        }
        other => panic!("expected action, got {other:?}"),
    }
}

#[test]
fn fixture_json_round_trip_keeps_semantics() {
    // The textual JSON won't be byte-identical (field order, whitespace),
    // but re-parsing the emitted JSON must give back an equivalent graph.
    let graph = load_fixture();
    let emitted = serde_json::to_string(&graph).expect("serialize");
    let reparsed: StrategyGraph = serde_json::from_str(&emitted).expect("re-parse");
    assert_eq!(reparsed.name, graph.name);
    assert_eq!(reparsed.nodes.len(), graph.nodes.len());
    Engine::new()
        .load(reparsed)
        .expect("re-parsed must still validate");
}
