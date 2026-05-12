//! Strategy-graph types — the canonical, serializable description of a
//! trading strategy. A strategy is a directed acyclic graph of typed
//! nodes plus a risk envelope and a schedule. The shape mirrors
//! [`docs/architecture/strategy-graph.md`] exactly so a JSON fixture
//! from the docs round-trips through these types without translation.

use glitch_core::Side;
use glitch_risk::RiskEnvelope;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::duration::DurationLiteral;

/// Newtype around node identifier strings so the type signature reads
/// `NodeId` instead of `String` at every call site.
pub type NodeId = String;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyGraph {
    pub schema_version: String,
    pub name: String,
    pub schedule: Schedule,
    pub risk: RiskEnvelope,
    pub nodes: Vec<Node>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Schedule {
    OnEvent,
    OnInterval { every: DurationLiteral },
    OnTimer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    #[serde(flatten)]
    pub kind: NodeKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeKind {
    Source(SourceNode),
    Indicator(IndicatorNode),
    Condition(ConditionNode),
    Action(ActionNode),
    Timer(TimerNode),
    Var(VarNode),
}

impl NodeKind {
    /// Short name for diagnostics.
    pub fn label(&self) -> &'static str {
        match self {
            NodeKind::Source(_) => "source",
            NodeKind::Indicator(_) => "indicator",
            NodeKind::Condition(_) => "condition",
            NodeKind::Action(_) => "action",
            NodeKind::Timer(_) => "timer",
            NodeKind::Var(_) => "var",
        }
    }

    /// Whether downstream nodes can consume this node as a numeric input.
    pub fn produces_numeric(&self) -> bool {
        matches!(
            self,
            NodeKind::Source(_) | NodeKind::Indicator(_) | NodeKind::Var(_)
        )
    }

    /// Whether this node can be used as an `action.trigger`.
    pub fn is_triggerable(&self) -> bool {
        matches!(self, NodeKind::Condition(_) | NodeKind::Timer(_))
    }
}

// ── Source ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceNode {
    #[serde(default)]
    pub venue: VenueChoice,
    #[serde(flatten)]
    pub target: SourceTarget,
    pub field: SourceField,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VenueChoice {
    #[default]
    Auto,
    Binance,
    Polymarket,
    Uniswap,
}

/// Two valid source addresses: an asset name (spot/perp) or a
/// prediction-market reference. Both share `venue` and `field` on the
/// outer struct; this enum carries only the target-specific fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SourceTarget {
    Asset { asset: String },
    Market { market: PredictionMarketRef },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PredictionMarketRef {
    pub slug: String,
    pub outcome: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SourceField {
    Price,
    Bid,
    Ask,
    Mid,
    Volume,
    FundingRate,
}

// ── Indicator ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndicatorNode {
    #[serde(flatten)]
    pub function: Indicator,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "fn", rename_all = "snake_case")]
pub enum Indicator {
    Sma {
        input: NodeId,
        window: DurationLiteral,
    },
    Ema {
        input: NodeId,
        window: DurationLiteral,
    },
    RollingMax {
        input: NodeId,
        window: DurationLiteral,
    },
    RollingMin {
        input: NodeId,
        window: DurationLiteral,
    },
    PctChange {
        input: NodeId,
        window: DurationLiteral,
    },
    PctChangeFrom {
        input: NodeId,
        #[serde(rename = "ref")]
        reference: NodeId,
    },
    Zscore {
        input: NodeId,
        window: DurationLiteral,
    },
}

impl Indicator {
    /// Identifiers of upstream nodes whose values feed this indicator.
    pub fn inputs(&self) -> Vec<&NodeId> {
        match self {
            Indicator::Sma { input, .. }
            | Indicator::Ema { input, .. }
            | Indicator::RollingMax { input, .. }
            | Indicator::RollingMin { input, .. }
            | Indicator::PctChange { input, .. }
            | Indicator::Zscore { input, .. } => vec![input],
            Indicator::PctChangeFrom { input, reference } => vec![input, reference],
        }
    }
}

// ── Condition ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConditionNode {
    #[serde(flatten)]
    pub op: Condition,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Condition {
    Lt {
        input: NodeId,
        value: Decimal,
    },
    Gt {
        input: NodeId,
        value: Decimal,
    },
    Between {
        input: NodeId,
        low: Decimal,
        high: Decimal,
    },
    CrossesAbove {
        input: NodeId,
        value: Decimal,
    },
    CrossesBelow {
        input: NodeId,
        value: Decimal,
    },
    Crossover {
        a: NodeId,
        b: NodeId,
    },
    And {
        inputs: Vec<NodeId>,
    },
    Or {
        inputs: Vec<NodeId>,
    },
    Not {
        input: NodeId,
    },
}

impl Condition {
    /// Identifiers of upstream nodes this condition depends on.
    pub fn inputs(&self) -> Vec<&NodeId> {
        match self {
            Condition::Lt { input, .. }
            | Condition::Gt { input, .. }
            | Condition::Between { input, .. }
            | Condition::CrossesAbove { input, .. }
            | Condition::CrossesBelow { input, .. }
            | Condition::Not { input, .. } => vec![input],
            Condition::Crossover { a, b } => vec![a, b],
            Condition::And { inputs } | Condition::Or { inputs } => inputs.iter().collect(),
        }
    }

    /// Whether each input must produce a numeric value (vs another bool).
    pub fn expects_numeric_inputs(&self) -> bool {
        !matches!(
            self,
            Condition::And { .. } | Condition::Or { .. } | Condition::Not { .. }
        )
    }
}

// ── Action ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionNode {
    pub trigger: NodeId,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    OpenPosition {
        side: Side,
        asset: String,
        size: SizeLiteral,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leverage: Option<u32>,
    },
    ClosePosition {
        asset: String,
    },
    PlaceOrder {
        side: Side,
        asset: String,
        size: SizeLiteral,
        limit: Decimal,
    },
    CancelAll,
    SetStop {
        pct: Decimal,
    },
    SetTakeProfit {
        pct: Decimal,
    },
}

/// Size literal as written in the strategy-graph JSON
/// (`{ "pct_portfolio": 0.05 }`) — distinct from
/// `glitch-risk::SizeSpec`'s `{ "unit": ..., "value": ... }` shape.
/// The runtime translates this into the risk-side type when emitting
/// intents.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeLiteral {
    PctPortfolio(Decimal),
    NotionalUsd(Decimal),
    BaseQty(Decimal),
}

// ── Timer + Var ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "fn", rename_all = "snake_case")]
pub enum TimerNode {
    Every {
        interval: DurationLiteral,
    },
    At {
        time: String,
    },
    After {
        condition: NodeId,
        delay: DurationLiteral,
    },
}

impl TimerNode {
    pub fn inputs(&self) -> Vec<&NodeId> {
        match self {
            TimerNode::After { condition, .. } => vec![condition],
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VarNode {
    pub initial: Decimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn schedule_on_event() {
        let s: Schedule = serde_json::from_str(r#"{"type":"on_event"}"#).unwrap();
        assert!(matches!(s, Schedule::OnEvent));
    }

    #[test]
    fn schedule_on_interval_round_trip() {
        let s: Schedule = serde_json::from_str(r#"{"type":"on_interval","every":"5m"}"#).unwrap();
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("on_interval"));
        assert!(json.contains("5m"));
    }

    #[test]
    fn source_with_asset() {
        let json = r#"{"id":"p","kind":"source","venue":"auto","asset":"BTC","field":"price"}"#;
        let node: Node = serde_json::from_str(json).unwrap();
        match &node.kind {
            NodeKind::Source(s) => {
                assert_eq!(s.venue, VenueChoice::Auto);
                assert_eq!(s.field, SourceField::Price);
                match &s.target {
                    SourceTarget::Asset { asset } => assert_eq!(asset, "BTC"),
                    _ => panic!("expected asset target"),
                }
            }
            _ => panic!("expected source"),
        }
    }

    #[test]
    fn source_with_prediction_market() {
        let json = r#"{
            "id":"no",
            "kind":"source",
            "venue":"polymarket",
            "market":{"slug":"btc-up","outcome":"no"},
            "field":"ask"
        }"#;
        let node: Node = serde_json::from_str(json).unwrap();
        match &node.kind {
            NodeKind::Source(s) => match &s.target {
                SourceTarget::Market { market } => {
                    assert_eq!(market.slug, "btc-up");
                    assert_eq!(market.outcome, "no");
                }
                _ => panic!("expected market target"),
            },
            _ => panic!("expected source"),
        }
    }

    #[test]
    fn indicator_inputs() {
        let i = Indicator::PctChangeFrom {
            input: "a".into(),
            reference: "b".into(),
        };
        let inputs: Vec<&str> = i.inputs().into_iter().map(String::as_str).collect();
        assert_eq!(inputs, vec!["a", "b"]);
    }

    #[test]
    fn condition_inputs() {
        let c = Condition::And {
            inputs: vec!["a".into(), "b".into(), "c".into()],
        };
        assert_eq!(c.inputs().len(), 3);
        assert!(!c.expects_numeric_inputs());
    }

    #[test]
    fn action_open_position_round_trip() {
        let json = r#"{
            "id":"buy",
            "kind":"action",
            "trigger":"trig",
            "action":"open_position",
            "side":"buy",
            "asset":"BTC",
            "size":{"pct_portfolio":"0.05"},
            "leverage":10
        }"#;
        let node: Node = serde_json::from_str(json).unwrap();
        match &node.kind {
            NodeKind::Action(a) => {
                assert_eq!(a.trigger, "trig");
                match &a.action {
                    Action::OpenPosition {
                        side,
                        asset,
                        size,
                        leverage,
                    } => {
                        assert_eq!(*side, Side::Buy);
                        assert_eq!(asset, "BTC");
                        assert!(matches!(size, SizeLiteral::PctPortfolio(v) if *v == d("0.05")));
                        assert_eq!(*leverage, Some(10));
                    }
                    _ => panic!("expected open_position"),
                }
            }
            _ => panic!("expected action"),
        }
    }
}
