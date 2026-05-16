//! Strategy-graph interpreter. Drives a [`StrategyHandle`] forward one
//! [`AggregatedEvent`] at a time.
//!
//! `Interpreter::on_event` is pure graph evaluation: it updates source
//! values, walks the plan's topological order to refresh indicators and
//! conditions, then returns the set of actions whose triggers
//! transitioned `false → true` on this tick, each carrying the
//! translated [`OrderIntent`] ready for risk + routing.
//!
//! Aggregator subscription, risk pre-check, and venue routing are *not*
//! done here — that wiring lives one layer up (today: the integration
//! bot; tomorrow: a dedicated async driver). Keeping `on_event`
//! synchronous makes the interpreter deterministic and trivial to drive
//! from fixtures.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use glitch_aggregator::AggregatedEvent;
use glitch_core::MarketEvent;
use glitch_risk::{IntentKind, OrderIntent, SizeSpec, Tif};
use rust_decimal::Decimal;
use tracing::{debug, warn};

use crate::conditions::ConditionEvaluator;
use crate::engine::StrategyHandle;
use crate::graph::{
    Action, ActionNode, Node, NodeId, NodeKind, SizeLiteral, SourceField, SourceTarget,
};
use crate::indicators::IndicatorEvaluator;

/// `(asset, field) → source-node ids` index built once at construction.
type SourceIndex = HashMap<(String, SourceField), Vec<NodeId>>;

/// One action that fired on a tick. `intent` is `Some` when the
/// interpreter can translate the action into a self-contained
/// [`OrderIntent`] (`open_position`, `place_order`). The remaining
/// action variants need runtime position context (close, cancel, stop,
/// take-profit) and arrive as `intent: None`; the caller is responsible
/// for resolving them once a position store exists (tracked as a
/// follow-on to Phase 3).
#[derive(Debug, Clone)]
pub struct FiredAction {
    pub node_id: NodeId,
    pub action: Action,
    pub intent: Option<OrderIntent>,
}

pub struct Interpreter {
    handle: StrategyHandle,
    strategy_id: String,
    nodes_by_id: HashMap<NodeId, Node>,

    // Source dispatch: (asset_name, field) → source-node ids that should
    // receive this update. Only `Asset` sources are indexed here today;
    // see notes in `build_source_index`.
    source_index: SourceIndex,
    // Preferred price source per asset, used to stamp `intent.limit`
    // when an action doesn't carry an explicit limit price.
    price_source_for_asset: HashMap<String, NodeId>,

    numeric_values: HashMap<NodeId, Decimal>,
    boolean_values: HashMap<NodeId, bool>,
    last_trigger_values: HashMap<NodeId, bool>,
    indicators: HashMap<NodeId, IndicatorEvaluator>,
    conditions: HashMap<NodeId, ConditionEvaluator>,
}

impl Interpreter {
    pub fn new(handle: StrategyHandle, strategy_id: impl Into<String>) -> Self {
        let strategy_id = strategy_id.into();
        let mut nodes_by_id: HashMap<NodeId, Node> =
            HashMap::with_capacity(handle.graph.nodes.len());
        let mut indicators = HashMap::new();
        let mut conditions = HashMap::new();
        let mut numeric_values = HashMap::new();

        for node in &handle.graph.nodes {
            match &node.kind {
                NodeKind::Indicator(i) => {
                    indicators.insert(
                        node.id.clone(),
                        IndicatorEvaluator::for_indicator(&i.function),
                    );
                }
                NodeKind::Condition(c) => {
                    conditions.insert(node.id.clone(), ConditionEvaluator::for_condition(&c.op));
                }
                NodeKind::Var(v) => {
                    numeric_values.insert(node.id.clone(), v.initial);
                }
                _ => {}
            }
            nodes_by_id.insert(node.id.clone(), node.clone());
        }

        let (source_index, price_source_for_asset) = build_source_index(&handle.graph.nodes);

        Self {
            handle,
            strategy_id,
            nodes_by_id,
            source_index,
            price_source_for_asset,
            numeric_values,
            boolean_values: HashMap::new(),
            last_trigger_values: HashMap::new(),
            indicators,
            conditions,
        }
    }

    pub fn strategy_id(&self) -> &str {
        &self.strategy_id
    }

    /// Read-only snapshot of current node values — useful for tests and
    /// for the eventual run-detail page.
    pub fn numeric_values(&self) -> &HashMap<NodeId, Decimal> {
        &self.numeric_values
    }

    /// Dispatch one aggregated event. Updates the matching sources,
    /// re-evaluates dependents in plan order, and returns every action
    /// whose trigger transitioned `false → true` on this tick.
    pub fn on_event(&mut self, event: &AggregatedEvent) -> Vec<FiredAction> {
        let now = event.inner.timestamp();
        let asset = event.asset.as_str();
        let mut touched = false;

        for (field, value) in fields_from_event(&event.inner) {
            let key = (asset.to_string(), field);
            if let Some(ids) = self.source_index.get(&key) {
                for id in ids.clone() {
                    self.numeric_values.insert(id, value);
                    touched = true;
                }
            }
        }

        if !touched {
            // No source node matches this asset/field — nothing to do.
            return Vec::new();
        }

        self.tick_graph(now)
    }

    /// Walk topo order once; return actions whose triggers just went
    /// false → true.
    fn tick_graph(&mut self, now: DateTime<Utc>) -> Vec<FiredAction> {
        let order = self.handle.plan.topo_order.clone();
        for id in &order {
            // Clone the node out so we don't hold an immutable borrow of
            // `self.nodes_by_id` across the evaluation step (which
            // mutates other fields on self).
            let Some(node) = self.nodes_by_id.get(id).cloned() else {
                continue;
            };
            match &node.kind {
                NodeKind::Source(_) | NodeKind::Var(_) => {
                    // Source values are written in `on_event`; vars are
                    // seeded in `new`. Nothing to do here.
                }
                NodeKind::Indicator(ind) => {
                    let inputs = ind.function.inputs();
                    // Primary input is always the first entry.
                    let Some(primary_id) = inputs.first() else {
                        continue;
                    };
                    let Some(primary) = self.numeric_values.get(*primary_id).copied() else {
                        continue;
                    };
                    let reference = inputs
                        .get(1)
                        .and_then(|rid| self.numeric_values.get(*rid).copied());
                    let Some(eval) = self.indicators.get_mut(id) else {
                        continue;
                    };
                    if let Some(v) = eval.evaluate(now, primary, reference) {
                        self.numeric_values.insert(id.clone(), v);
                    }
                }
                NodeKind::Condition(_) => {
                    let Some(eval) = self.conditions.get_mut(id) else {
                        continue;
                    };
                    if let Some(b) = eval.evaluate(&self.numeric_values, &self.boolean_values) {
                        self.boolean_values.insert(id.clone(), b);
                    }
                }
                NodeKind::Action(_) | NodeKind::Timer(_) => {
                    // Actions handled in the firing pass below; timers
                    // are not yet evaluated (see runtime.rs notes).
                }
            }
        }

        // Firing pass.
        let mut fired = Vec::new();
        for id in &order {
            let Some(node) = self.nodes_by_id.get(id).cloned() else {
                continue;
            };
            let NodeKind::Action(action_node) = node.kind else {
                continue;
            };
            let trigger_id = &action_node.trigger;
            let Some(&current) = self.boolean_values.get(trigger_id) else {
                continue;
            };
            let previous = self.last_trigger_values.get(trigger_id).copied();
            self.last_trigger_values.insert(trigger_id.clone(), current);
            // Strict false → true edge. None → true does not fire (the
            // condition is required to evaluate to false at least once
            // before we'll arm a transition).
            if current && previous == Some(false) {
                let intent = self.translate(&action_node);
                debug!(
                    strategy_id = %self.strategy_id,
                    action = %id,
                    trigger = %trigger_id,
                    has_intent = intent.is_some(),
                    "interpreter: action fired"
                );
                fired.push(FiredAction {
                    node_id: id.clone(),
                    action: action_node.action.clone(),
                    intent,
                });
            }
        }
        fired
    }

    fn translate(&self, action_node: &ActionNode) -> Option<OrderIntent> {
        match &action_node.action {
            Action::OpenPosition {
                side,
                asset,
                size,
                leverage,
            } => Some(OrderIntent {
                strategy_id: self.strategy_id.clone(),
                asset: asset.clone(),
                side: *side,
                size: size_literal_to_spec(size),
                leverage: *leverage,
                kind: IntentKind::OpenPosition,
                venue_hint: None,
                limit: self.last_price_for(asset),
                time_in_force: Tif::Gtc,
            }),
            Action::PlaceOrder {
                side,
                asset,
                size,
                limit,
            } => Some(OrderIntent {
                strategy_id: self.strategy_id.clone(),
                asset: asset.clone(),
                side: *side,
                size: size_literal_to_spec(size),
                leverage: None,
                kind: IntentKind::LimitOrder,
                venue_hint: None,
                limit: Some(*limit),
                time_in_force: Tif::Gtc,
            }),
            Action::ClosePosition { asset } => {
                warn!(
                    asset = %asset,
                    "interpreter: close_position needs runtime position context; not translated"
                );
                None
            }
            Action::CancelAll => {
                warn!("interpreter: cancel_all not translated (needs broker handle)");
                None
            }
            Action::SetStop { .. } | Action::SetTakeProfit { .. } => {
                warn!("interpreter: set_stop / set_take_profit not translated yet");
                None
            }
        }
    }

    fn last_price_for(&self, asset: &str) -> Option<Decimal> {
        let id = self.price_source_for_asset.get(asset)?;
        self.numeric_values.get(id).copied()
    }
}

fn size_literal_to_spec(lit: &SizeLiteral) -> SizeSpec {
    match lit {
        SizeLiteral::PctPortfolio(v) => SizeSpec::PctPortfolio { value: *v },
        SizeLiteral::NotionalUsd(v) => SizeSpec::NotionalUsd { value: *v },
        SizeLiteral::BaseQty(v) => SizeSpec::BaseQty { value: *v },
    }
}

/// Extract every `(field, value)` an event makes available. A quote
/// implicitly updates bid, ask, mid, *and* price (mid). A trade updates
/// price and volume.
fn fields_from_event(ev: &MarketEvent) -> Vec<(SourceField, Decimal)> {
    match ev {
        MarketEvent::QuoteUpdate(q) => {
            let two = Decimal::from(2);
            let mid = (q.bid_price + q.ask_price) / two;
            vec![
                (SourceField::Bid, q.bid_price),
                (SourceField::Ask, q.ask_price),
                (SourceField::Mid, mid),
                (SourceField::Price, mid),
            ]
        }
        MarketEvent::Trade(t) => vec![(SourceField::Price, t.price), (SourceField::Volume, t.qty)],
    }
}

/// Build (asset, field) → source-id index plus the per-asset preferred
/// price source. `Market` sources are not yet dispatched — the
/// aggregator's prediction-market asset-name convention is still TBD;
/// any prediction-market sources warn at construction time and are
/// skipped at runtime until a fixture exercises them.
fn build_source_index(nodes: &[Node]) -> (SourceIndex, HashMap<String, NodeId>) {
    let mut index: SourceIndex = HashMap::new();
    let mut price_for: HashMap<String, NodeId> = HashMap::new();
    for node in nodes {
        let NodeKind::Source(src) = &node.kind else {
            continue;
        };
        match &src.target {
            SourceTarget::Asset { asset } => {
                index
                    .entry((asset.clone(), src.field))
                    .or_default()
                    .push(node.id.clone());
                // First Price source wins; otherwise first Mid wins;
                // otherwise the first source we see.
                let want_replace = match (price_for.get(asset), src.field) {
                    (None, _) => true,
                    (Some(_), SourceField::Price) => true,
                    (Some(existing), SourceField::Mid) => {
                        // Only replace a non-Price entry.
                        nodes.iter().find(|n| &n.id == existing).is_some_and(|n| {
                            !matches!(
                                n.kind,
                                NodeKind::Source(ref s) if s.field == SourceField::Price
                            )
                        })
                    }
                    _ => false,
                };
                if want_replace {
                    price_for.insert(asset.clone(), node.id.clone());
                }
            }
            SourceTarget::Market { market } => {
                warn!(
                    slug = %market.slug,
                    outcome = %market.outcome,
                    "interpreter: prediction-market sources are not yet dispatched; ignoring"
                );
            }
        }
    }
    (index, price_for)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use chrono::TimeZone;
    use glitch_aggregator::AggregatedEvent;
    use glitch_core::{Symbol, TradeUpdate, Venue};
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).single().unwrap()
    }

    fn trade_event(asset: &str, price: Decimal, when: DateTime<Utc>) -> AggregatedEvent {
        AggregatedEvent::new(
            asset.to_string(),
            glitch_aggregator::Universe::Spot,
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

    fn btc_drawdown_graph() -> &'static str {
        r#"{
            "schema_version":"1.0.0",
            "name":"btc-drawdown-buy",
            "schedule":{"type":"on_event"},
            "risk":{
                "max_notional_pct_portfolio":"0.05",
                "max_leverage":10
            },
            "nodes":[
                {"id":"p_btc","kind":"source","venue":"auto","asset":"BTC","field":"price"},
                {"id":"high1h","kind":"indicator","fn":"rolling_max","input":"p_btc","window":"1h"},
                {"id":"drop","kind":"indicator","fn":"pct_change_from","input":"p_btc","ref":"high1h"},
                {"id":"trig","kind":"condition","op":"lt","input":"drop","value":"-0.10"},
                {"id":"buy","kind":"action","trigger":"trig",
                 "action":"open_position","side":"buy","asset":"BTC",
                 "size":{"pct_portfolio":"0.05"},"leverage":10}
            ]
        }"#
    }

    #[test]
    fn no_actions_before_threshold() {
        let handle = Engine::new().load_json(btc_drawdown_graph()).unwrap();
        let mut interp = Interpreter::new(handle, "test");

        // Establish a 1h high at $100,000 and stay near it.
        for i in 0..5 {
            let ev = trade_event("BTC", d("100000"), ts(i * 60));
            assert!(interp.on_event(&ev).is_empty());
        }
        // Tiny dip (-1%): doesn't trip the -10% threshold.
        let ev = trade_event("BTC", d("99000"), ts(360));
        assert!(interp.on_event(&ev).is_empty());
    }

    #[test]
    fn fires_on_threshold_crossing() {
        let handle = Engine::new().load_json(btc_drawdown_graph()).unwrap();
        let mut interp = Interpreter::new(handle, "test");

        // Build a high.
        let _ = interp.on_event(&trade_event("BTC", d("100000"), ts(0)));
        let _ = interp.on_event(&trade_event("BTC", d("100000"), ts(60)));
        // Small dip first so the condition has a `Some(false)` baseline.
        let _ = interp.on_event(&trade_event("BTC", d("99500"), ts(120)));
        // Big drop: -11% from $100,000 → trigger fires.
        let fired = interp.on_event(&trade_event("BTC", d("89000"), ts(180)));

        assert_eq!(fired.len(), 1);
        let f = &fired[0];
        assert_eq!(f.node_id, "buy");
        let intent = f.intent.as_ref().expect("open_position translates");
        assert_eq!(intent.asset, "BTC");
        assert_eq!(intent.strategy_id, "test");
        assert!(matches!(intent.kind, IntentKind::OpenPosition));
        assert_eq!(intent.leverage, Some(10));
        match &intent.size {
            SizeSpec::PctPortfolio { value } => assert_eq!(*value, d("0.05")),
            other => panic!("expected PctPortfolio, got {other:?}"),
        }
        // Limit was stamped from the latest known price.
        assert_eq!(intent.limit, Some(d("89000")));
    }

    #[test]
    fn does_not_re_fire_while_trigger_stays_true() {
        let handle = Engine::new().load_json(btc_drawdown_graph()).unwrap();
        let mut interp = Interpreter::new(handle, "test");
        let _ = interp.on_event(&trade_event("BTC", d("100000"), ts(0)));
        let _ = interp.on_event(&trade_event("BTC", d("99500"), ts(60)));
        let first = interp.on_event(&trade_event("BTC", d("89000"), ts(120)));
        assert_eq!(first.len(), 1);
        // Still below the threshold — should not fire again.
        let second = interp.on_event(&trade_event("BTC", d("85000"), ts(180)));
        assert!(second.is_empty());
    }

    #[test]
    fn unrelated_asset_event_is_ignored() {
        let handle = Engine::new().load_json(btc_drawdown_graph()).unwrap();
        let mut interp = Interpreter::new(handle, "test");
        assert!(interp
            .on_event(&trade_event("ETH", d("3000"), ts(0)))
            .is_empty());
        assert!(interp.numeric_values().get("p_btc").is_none());
    }
}
