//! `glitch-strategy-engine` — the strategy-graph validator, planner,
//! and (eventually) interpreter. See
//! [`docs/architecture/strategy-graph.md`].
//!
//! This crate currently ships **Slice A** of the engine work:
//! - Strategy-graph types ([`graph::StrategyGraph`], [`graph::Node`],
//!   [`graph::NodeKind`]) with full `serde` round-trip against the
//!   canonical example fixture.
//! - [`validator::validate`] — schema, reference resolution, type
//!   compatibility, directed-acyclic-graph + risk-envelope checks.
//! - [`planner::Plan`] — topological order and source set.
//! - [`engine::Engine::load`] — composes the above into a validated
//!   [`engine::StrategyHandle`] ready for the upcoming interpreter.
//!
//! Slice B will add the indicator library, condition evaluation,
//! action firing through `glitch-aggregator::Aggregator::route` /
//! `glitch-risk::RiskService::check`, and a fixtures-driven test for
//! the BTC drawdown example.

pub mod duration;
pub mod engine;
pub mod error;
pub mod graph;
pub mod planner;
pub mod validator;

pub use duration::DurationLiteral;
pub use engine::{Engine, StrategyHandle};
pub use error::{EngineError, ValidationError};
pub use graph::{
    Action, ActionNode, Condition, ConditionNode, Indicator, IndicatorNode, Node, NodeId, NodeKind,
    Schedule, SizeLiteral, SourceField, SourceNode, SourceTarget, StrategyGraph, TimerNode,
    VarNode, VenueChoice,
};
pub use planner::{Plan, SourceKey};
