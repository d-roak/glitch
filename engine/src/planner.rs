//! Planner — takes a validated [`StrategyGraph`] and produces a
//! [`Plan`]: topologically-sorted node order plus the set of data
//! sources that need to be subscribed when the strategy starts.
//!
//! The validator runs first (`validator::validate`) so the planner can
//! assume every reference resolves; the only structural error the
//! planner itself can surface is a cycle.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::error::ValidationError;
use crate::graph::{NodeId, NodeKind, SourceField, SourceTarget, StrategyGraph};

/// Source subscription request the engine needs from
/// `glitch-aggregator`. `Asset(name)` for spot/perp; the prediction-market
/// shape carries slug + outcome.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SourceKey {
    Asset {
        asset: String,
        field: SourceField,
    },
    PredictionMarket {
        slug: String,
        outcome: String,
        field: SourceField,
    },
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub topo_order: Vec<NodeId>,
    pub sources: Vec<SourceKey>,
}

impl Plan {
    pub fn build(doc: &StrategyGraph) -> Result<Self, ValidationError> {
        let topo_order = topological_sort(doc)?;
        let sources = collect_sources(doc);
        Ok(Self {
            topo_order,
            sources,
        })
    }
}

/// Inputs a node consumes — for building the dependency graph. Sources
/// and `Var`s have no inputs.
fn dependencies(kind: &NodeKind) -> Vec<&NodeId> {
    match kind {
        NodeKind::Source(_) | NodeKind::Var(_) => Vec::new(),
        NodeKind::Indicator(i) => i.function.inputs(),
        NodeKind::Condition(c) => c.op.inputs(),
        NodeKind::Action(a) => vec![&a.trigger],
        NodeKind::Timer(t) => t.inputs(),
    }
}

fn topological_sort(doc: &StrategyGraph) -> Result<Vec<NodeId>, ValidationError> {
    let n = doc.nodes.len();
    let mut indegree: HashMap<&str, usize> = HashMap::with_capacity(n);
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::with_capacity(n);
    for node in &doc.nodes {
        indegree.entry(node.id.as_str()).or_insert(0);
        for dep in dependencies(&node.kind) {
            *indegree.entry(node.id.as_str()).or_insert(0) += 1;
            dependents
                .entry(dep.as_str())
                .or_default()
                .push(node.id.as_str());
        }
    }

    let mut ready: VecDeque<&str> = indegree
        .iter()
        .filter_map(|(k, v)| (*v == 0).then_some(*k))
        .collect();

    let mut order = Vec::with_capacity(n);
    while let Some(id) = ready.pop_front() {
        order.push(id.to_string());
        if let Some(downstream) = dependents.get(id) {
            for next in downstream {
                let entry = indegree.get_mut(*next).expect("indegree initialised");
                *entry -= 1;
                if *entry == 0 {
                    ready.push_back(next);
                }
            }
        }
    }

    if order.len() != n {
        let cycle_member = doc
            .nodes
            .iter()
            .find(|node| indegree.get(node.id.as_str()).is_some_and(|d| *d > 0))
            .map(|node| node.id.clone())
            .unwrap_or_default();
        return Err(ValidationError::Cycle(cycle_member));
    }

    Ok(order)
}

fn collect_sources(doc: &StrategyGraph) -> Vec<SourceKey> {
    let mut seen: HashSet<SourceKey> = HashSet::new();
    let mut out = Vec::new();
    for node in &doc.nodes {
        if let NodeKind::Source(s) = &node.kind {
            let key = match &s.target {
                SourceTarget::Asset { asset } => SourceKey::Asset {
                    asset: asset.clone(),
                    field: s.field,
                },
                SourceTarget::Market { market } => SourceKey::PredictionMarket {
                    slug: market.slug.clone(),
                    outcome: market.outcome.clone(),
                    field: s.field,
                },
            };
            if seen.insert(key.clone()) {
                out.push(key);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{
        Action, ActionNode, Condition, ConditionNode, Indicator, IndicatorNode, Node, NodeKind,
        Schedule, SizeLiteral, SourceField, SourceNode, SourceTarget, StrategyGraph, VenueChoice,
    };
    use glitch_core::Side;
    use glitch_risk::RiskEnvelope;
    use rust_decimal::Decimal;

    fn doc(nodes: Vec<Node>) -> StrategyGraph {
        StrategyGraph {
            schema_version: "1.0.0".into(),
            name: "t".into(),
            schedule: Schedule::OnEvent,
            risk: RiskEnvelope::default(),
            nodes,
        }
    }

    fn source(id: &str, asset: &str, field: SourceField) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Source(SourceNode {
                venue: VenueChoice::Auto,
                target: SourceTarget::Asset {
                    asset: asset.into(),
                },
                field,
            }),
        }
    }

    fn sma(id: &str, input: &str) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Indicator(IndicatorNode {
                function: Indicator::Sma {
                    input: input.into(),
                    window: crate::duration::DurationLiteral::from_seconds(60),
                },
            }),
        }
    }

    fn lt(id: &str, input: &str) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Condition(ConditionNode {
                op: Condition::Lt {
                    input: input.into(),
                    value: Decimal::ZERO,
                },
            }),
        }
    }

    fn action(id: &str, trigger: &str) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Action(ActionNode {
                trigger: trigger.into(),
                action: Action::OpenPosition {
                    side: Side::Buy,
                    asset: "BTC".into(),
                    size: SizeLiteral::PctPortfolio(Decimal::new(5, 2)),
                    leverage: None,
                },
            }),
        }
    }

    #[test]
    fn topo_order_respects_dependencies() {
        let d = doc(vec![
            action("a", "c"),
            lt("c", "i"),
            sma("i", "p"),
            source("p", "BTC", SourceField::Price),
        ]);
        let plan = Plan::build(&d).unwrap();
        let pos = |id: &str| plan.topo_order.iter().position(|n| n == id).unwrap();
        assert!(pos("p") < pos("i"));
        assert!(pos("i") < pos("c"));
        assert!(pos("c") < pos("a"));
    }

    #[test]
    fn collects_distinct_sources() {
        let d = doc(vec![
            source("p1", "BTC", SourceField::Price),
            source("p2", "BTC", SourceField::Price), // duplicate (asset, field)
            source("p3", "ETH", SourceField::Mid),
            lt("c1", "p1"),
            action("a1", "c1"),
        ]);
        let plan = Plan::build(&d).unwrap();
        assert_eq!(plan.sources.len(), 2);
    }

    #[test]
    fn detects_cycle() {
        // Indicator i depends on itself via input "i".
        let d = doc(vec![sma("i", "i"), lt("c", "i"), action("a", "c")]);
        let err = Plan::build(&d).unwrap_err();
        assert!(matches!(err, ValidationError::Cycle(_)));
    }
}
