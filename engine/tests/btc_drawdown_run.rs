//! Fixtures-driven end-to-end test for the canonical BTC drawdown
//! strategy. Loads `tests/fixtures/btc_drawdown.json`, drives a synthetic
//! price tape through the [`Interpreter`], and asserts the action
//! trace fires only on the false → true edge of the −10% drawdown
//! condition.

use std::path::PathBuf;
use std::str::FromStr;

use chrono::{DateTime, TimeZone, Utc};
use glitch_aggregator::{AggregatedEvent, Universe};
use glitch_core::{MarketEvent, Side, Symbol, TradeUpdate, Venue};
use glitch_risk::{IntentKind, SizeSpec};
use glitch_strategy_engine::{Action, Engine, Interpreter, SizeLiteral, StrategyGraph};
use rust_decimal::Decimal;

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn ts(secs: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(secs, 0).single().unwrap()
}

fn trade(asset: &str, price: Decimal, when: DateTime<Utc>) -> AggregatedEvent {
    AggregatedEvent::new(
        asset.to_string(),
        Universe::Spot,
        Venue::Binance,
        MarketEvent::Trade(TradeUpdate {
            venue: Venue::Binance,
            symbol: Symbol::new(asset, "USDT"),
            price,
            qty: Decimal::ONE,
            is_buyer_maker: false,
            timestamp: when,
        }),
    )
}

fn load_graph() -> StrategyGraph {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/btc_drawdown.json");
    let body = std::fs::read_to_string(path).expect("read fixture");
    serde_json::from_str(&body).expect("parse fixture")
}

#[test]
fn drawdown_fires_once_at_threshold_breach() {
    let graph = load_graph();
    let handle = Engine::new().load(graph).expect("engine.load");
    let mut interp = Interpreter::new(handle, "test-run");

    // Establish a 1-hour rolling high at $100,000.
    let mut t = 0i64;
    for _ in 0..20 {
        let _ = interp.on_event(&trade("BTC", d("100000"), ts(t)));
        t += 60;
    }
    // Hold near the high — small dips, none crossing the −10% threshold.
    for price in ["99800", "99500", "99700", "99000"] {
        let fired = interp.on_event(&trade("BTC", d(price), ts(t)));
        assert!(
            fired.is_empty(),
            "unexpected fire at {price}: {:?}",
            fired.iter().map(|f| &f.node_id).collect::<Vec<_>>()
        );
        t += 60;
    }

    // Sudden drop to $88,000 — that's −12% from the $100,000 high.
    let fired = interp.on_event(&trade("BTC", d("88000"), ts(t)));
    assert_eq!(fired.len(), 1, "expected exactly one action to fire");
    let f = &fired[0];
    assert_eq!(f.node_id, "buy");
    match &f.action {
        Action::OpenPosition {
            asset,
            side,
            size,
            leverage,
        } => {
            assert_eq!(asset, "BTC");
            assert_eq!(*side, Side::Buy);
            assert!(matches!(size, SizeLiteral::PctPortfolio(v) if *v == d("0.05")));
            assert_eq!(*leverage, Some(10));
        }
        other => panic!("unexpected action variant: {other:?}"),
    }
    let intent = f.intent.as_ref().expect("open_position must translate");
    assert_eq!(intent.asset, "BTC");
    assert_eq!(intent.strategy_id, "test-run");
    assert_eq!(intent.leverage, Some(10));
    assert!(matches!(intent.kind, IntentKind::OpenPosition));
    assert!(matches!(intent.size, SizeSpec::PctPortfolio { value } if value == d("0.05")));
    assert_eq!(intent.limit, Some(d("88000")));

    // Keep falling — trigger stays true, no re-fire.
    t += 60;
    assert!(interp.on_event(&trade("BTC", d("85000"), ts(t))).is_empty());
}

#[test]
fn drawdown_rearms_after_recovery() {
    let graph = load_graph();
    let handle = Engine::new().load(graph).expect("engine.load");
    let mut interp = Interpreter::new(handle, "test-run");

    let mut t = 0i64;
    // Build the high.
    for _ in 0..10 {
        let _ = interp.on_event(&trade("BTC", d("100000"), ts(t)));
        t += 60;
    }
    // Small dip so the trigger has a clean Some(false) baseline.
    let _ = interp.on_event(&trade("BTC", d("99000"), ts(t)));
    t += 60;

    // First breach.
    let first = interp.on_event(&trade("BTC", d("88000"), ts(t)));
    assert_eq!(first.len(), 1);
    t += 60;

    // Recover above the threshold. The rolling-1h max stays at $100,000
    // so the trigger flips Some(true) → Some(false).
    let _ = interp.on_event(&trade("BTC", d("99500"), ts(t)));
    t += 60;

    // Second breach — should fire again on the new false → true edge.
    let second = interp.on_event(&trade("BTC", d("85000"), ts(t)));
    assert_eq!(
        second.len(),
        1,
        "expected the trigger to re-arm and fire after recovery"
    );
}
