//! `glitch-strategy-engine` — the strategy-graph validator, planner,
//! and (eventually) interpreter. See
//! [`docs/architecture/strategy-graph.md`].
//!
//! This crate currently ships **Slices A + B** of the engine work:
//!
//! - Strategy-graph types ([`graph::StrategyGraph`], [`graph::Node`],
//!   [`graph::NodeKind`]) with full `serde` round-trip against the
//!   canonical example fixture.
//! - [`validator::validate`] — schema, reference resolution, type
//!   compatibility, directed-acyclic-graph + risk-envelope checks.
//! - [`planner::Plan`] — topological order and source set.
//! - [`indicators::IndicatorEvaluator`] — stateful evaluators for SMA,
//!   EMA, rolling max/min, pct-change, pct-change-from, and z-score.
//! - [`conditions::ConditionEvaluator`] — boolean predicates including
//!   the three crossing variants with previous-tick memory.
//! - [`runtime::Interpreter`] — synchronous, deterministic event
//!   dispatch. Given a [`engine::StrategyHandle`] it consumes
//!   [`glitch_aggregator::AggregatedEvent`]s and emits
//!   [`runtime::FiredAction`]s (translated `OrderIntent`s ready for
//!   risk + routing).
//! - [`engine::Engine::load`] — composes the above into a validated
//!   [`engine::StrategyHandle`].
//!
//! Async live driving (aggregator subscription + risk check + route)
//! and the backtest harness are tracked separately on the roadmap.

pub mod conditions;
pub mod duration;
pub mod engine;
pub mod error;
pub mod graph;
pub mod indicators;
pub mod planner;
pub mod runtime;
pub mod validator;

pub use conditions::ConditionEvaluator;
pub use duration::DurationLiteral;
pub use engine::{Engine, StrategyHandle};
pub use error::{EngineError, ValidationError};
pub use graph::{
    Action, ActionNode, Condition, ConditionNode, Indicator, IndicatorNode, Node, NodeId, NodeKind,
    Schedule, SizeLiteral, SourceField, SourceNode, SourceTarget, StrategyGraph, TimerNode,
    VarNode, VenueChoice,
};
pub use indicators::IndicatorEvaluator;
pub use planner::{Plan, SourceKey};
pub use runtime::{FiredAction, Interpreter};
