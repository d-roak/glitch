//! Engine entry point. Today (Slice A) [`Engine::load`] takes a
//! strategy graph, validates it, builds a plan, and returns a
//! [`StrategyHandle`] exposing the inputs the eventual interpreter
//! will need (source set + topological order). Slice B replaces the
//! inert handle with a `tokio::task`-driven event loop.

use crate::error::EngineError;
use crate::graph::StrategyGraph;
use crate::planner::Plan;
use crate::validator::validate;

#[derive(Debug, Default)]
pub struct Engine;

impl Engine {
    pub fn new() -> Self {
        Self
    }

    /// Validate + plan a strategy graph. Returns a [`StrategyHandle`]
    /// that future interpreter code can use to subscribe sources and
    /// start evaluation.
    pub fn load(&self, graph: StrategyGraph) -> Result<StrategyHandle, EngineError> {
        validate(&graph)?;
        let plan = Plan::build(&graph)?;
        Ok(StrategyHandle { graph, plan })
    }

    /// Parse + load in one shot.
    pub fn load_json(&self, json: &str) -> Result<StrategyHandle, EngineError> {
        let graph: StrategyGraph = serde_json::from_str(json)?;
        self.load(graph)
    }
}

#[derive(Debug, Clone)]
pub struct StrategyHandle {
    pub graph: StrategyGraph,
    pub plan: Plan,
}

impl StrategyHandle {
    pub fn name(&self) -> &str {
        &self.graph.name
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Convenience accessor — the subscription set the interpreter will
    /// register with `glitch-aggregator`.
    pub fn sources(&self) -> &[crate::planner::SourceKey] {
        &self.plan.sources
    }
}
