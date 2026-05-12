//! Strategy-graph validator. The single entry point — [`validate`] — runs every
//! structural check the engine needs before planning:
//!
//! 1. `schema_version` is in the supported range (`1.x`).
//! 2. Risk envelope passes [`RiskEnvelope::validate`].
//! 3. Node ids are unique.
//! 4. Every `NodeId` reference resolves to a known node.
//! 5. Type compatibility: indicators/conditions/actions only consume
//!    the kinds of nodes they're meant to.
//! 6. At least one `action` node exists.
//!
//! Cycle detection is handled by the planner (`planner::Plan::build`) —
//! validate first, then plan.

use std::collections::HashMap;

use crate::error::ValidationError;
use crate::graph::{Node, NodeId, NodeKind, StrategyGraph};

pub fn validate(doc: &StrategyGraph) -> Result<(), ValidationError> {
    check_version(&doc.schema_version)?;
    doc.risk.validate()?;

    let index = build_index(&doc.nodes)?;
    if !doc
        .nodes
        .iter()
        .any(|n| matches!(n.kind, NodeKind::Action(_)))
    {
        return Err(ValidationError::NoActions);
    }
    for node in &doc.nodes {
        check_node_refs(node, &index)?;
    }
    Ok(())
}

fn check_version(v: &str) -> Result<(), ValidationError> {
    if v.starts_with("1.") {
        Ok(())
    } else {
        Err(ValidationError::UnsupportedVersion(v.to_string()))
    }
}

pub(crate) fn build_index<'a>(
    nodes: &'a [Node],
) -> Result<HashMap<&'a str, &'a Node>, ValidationError> {
    let mut index = HashMap::with_capacity(nodes.len());
    for n in nodes {
        if index.insert(n.id.as_str(), n).is_some() {
            return Err(ValidationError::DuplicateNodeId(n.id.clone()));
        }
    }
    Ok(index)
}

fn check_node_refs(node: &Node, index: &HashMap<&str, &Node>) -> Result<(), ValidationError> {
    match &node.kind {
        NodeKind::Source(_) | NodeKind::Var(_) => Ok(()),
        NodeKind::Indicator(i) => {
            for input in i.function.inputs() {
                let referenced = resolve(&node.id, input, index)?;
                require_kind(&node.id, referenced, "numeric", |k| k.produces_numeric())?;
            }
            Ok(())
        }
        NodeKind::Condition(c) => {
            if c.op.expects_numeric_inputs() {
                for input in c.op.inputs() {
                    let referenced = resolve(&node.id, input, index)?;
                    require_kind(&node.id, referenced, "numeric", |k| k.produces_numeric())?;
                }
            } else {
                for input in c.op.inputs() {
                    let referenced = resolve(&node.id, input, index)?;
                    require_kind(&node.id, referenced, "condition", |k| {
                        matches!(k, NodeKind::Condition(_))
                    })?;
                }
            }
            Ok(())
        }
        NodeKind::Action(a) => {
            let trigger = resolve(&node.id, &a.trigger, index)?;
            require_kind(&node.id, trigger, "condition or timer", |k| {
                k.is_triggerable()
            })?;
            Ok(())
        }
        NodeKind::Timer(t) => {
            for input in t.inputs() {
                let referenced = resolve(&node.id, input, index)?;
                require_kind(&node.id, referenced, "condition", |k| {
                    matches!(k, NodeKind::Condition(_))
                })?;
            }
            Ok(())
        }
    }
}

fn resolve<'a>(
    from: &NodeId,
    target: &NodeId,
    index: &HashMap<&'a str, &'a Node>,
) -> Result<&'a Node, ValidationError> {
    index
        .get(target.as_str())
        .copied()
        .ok_or_else(|| ValidationError::UnresolvedRef {
            node: from.clone(),
            missing: target.clone(),
        })
}

fn require_kind(
    from: &NodeId,
    referenced: &Node,
    expected: &'static str,
    predicate: impl Fn(&NodeKind) -> bool,
) -> Result<(), ValidationError> {
    if predicate(&referenced.kind) {
        Ok(())
    } else {
        Err(ValidationError::WrongInputKind {
            node: from.clone(),
            expected,
            actual: referenced.kind.label(),
        })
    }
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

    fn source(id: &str, asset: &str) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Source(SourceNode {
                venue: VenueChoice::Auto,
                target: SourceTarget::Asset {
                    asset: asset.into(),
                },
                field: SourceField::Price,
            }),
        }
    }

    fn indicator(id: &str, input: &str, window_secs: u64) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Indicator(IndicatorNode {
                function: Indicator::Sma {
                    input: input.into(),
                    window: crate::duration::DurationLiteral::from_seconds(window_secs),
                },
            }),
        }
    }

    fn condition_lt(id: &str, input: &str, value: i64) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Condition(ConditionNode {
                op: Condition::Lt {
                    input: input.into(),
                    value: Decimal::from(value),
                },
            }),
        }
    }

    fn action(id: &str, trigger: &str, asset: &str) -> Node {
        Node {
            id: id.into(),
            kind: NodeKind::Action(ActionNode {
                trigger: trigger.into(),
                action: Action::OpenPosition {
                    side: Side::Buy,
                    asset: asset.into(),
                    size: SizeLiteral::PctPortfolio(Decimal::new(5, 2)),
                    leverage: Some(10),
                },
            }),
        }
    }

    fn doc(nodes: Vec<Node>) -> StrategyGraph {
        StrategyGraph {
            schema_version: "1.0.0".into(),
            name: "t".into(),
            schedule: Schedule::OnEvent,
            risk: RiskEnvelope::default(),
            nodes,
        }
    }

    #[test]
    fn valid_minimal_doc() {
        let d = doc(vec![
            source("p", "BTC"),
            indicator("avg", "p", 300),
            condition_lt("trig", "avg", 0),
            action("buy", "trig", "BTC"),
        ]);
        validate(&d).unwrap();
    }

    #[test]
    fn rejects_unresolved_ref() {
        let d = doc(vec![source("p", "BTC"), action("buy", "ghost", "BTC")]);
        let err = validate(&d).unwrap_err();
        assert!(matches!(err, ValidationError::UnresolvedRef { .. }));
    }

    #[test]
    fn rejects_duplicate_id() {
        let d = doc(vec![
            source("p", "BTC"),
            source("p", "ETH"),
            action("a", "p", "BTC"),
        ]);
        // Action's trigger points at the source (wrong kind), but we hit
        // the duplicate-id check first.
        let err = validate(&d).unwrap_err();
        assert!(matches!(err, ValidationError::DuplicateNodeId(_)));
    }

    #[test]
    fn rejects_action_trigger_not_condition() {
        let d = doc(vec![source("p", "BTC"), action("a", "p", "BTC")]);
        let err = validate(&d).unwrap_err();
        match err {
            ValidationError::WrongInputKind {
                expected, actual, ..
            } => {
                assert!(expected.contains("condition") || expected.contains("timer"));
                assert_eq!(actual, "source");
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn rejects_condition_with_non_numeric_input() {
        // condition_lt expects numeric input; pointing it at another
        // condition should fail.
        let d = doc(vec![
            source("p", "BTC"),
            condition_lt("c1", "p", 0),
            condition_lt("c2", "c1", 0), // c1 is a condition, not numeric
            action("a", "c2", "BTC"),
        ]);
        let err = validate(&d).unwrap_err();
        assert!(matches!(err, ValidationError::WrongInputKind { .. }));
    }

    #[test]
    fn no_actions_is_rejected() {
        let d = doc(vec![source("p", "BTC"), condition_lt("c", "p", 0)]);
        let err = validate(&d).unwrap_err();
        assert!(matches!(err, ValidationError::NoActions));
    }

    #[test]
    fn rejects_bad_version() {
        let mut d = doc(vec![
            source("p", "BTC"),
            condition_lt("c", "p", 0),
            action("a", "c", "BTC"),
        ]);
        d.schema_version = "2.0.0".into();
        let err = validate(&d).unwrap_err();
        assert!(matches!(err, ValidationError::UnsupportedVersion(_)));
    }

    #[test]
    fn rejects_bad_risk_envelope() {
        let mut d = doc(vec![
            source("p", "BTC"),
            condition_lt("c", "p", 0),
            action("a", "c", "BTC"),
        ]);
        d.risk = RiskEnvelope {
            max_leverage: Some(999),
            ..Default::default()
        };
        let err = validate(&d).unwrap_err();
        assert!(matches!(err, ValidationError::Risk(_)));
    }
}
