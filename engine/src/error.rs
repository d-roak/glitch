//! Engine errors. [`ValidationError`] is structural — surfaced from
//! validator + planner. [`EngineError`] is the top-level type returned
//! by [`crate::Engine::load`] and friends.

use glitch_risk::EnvelopeError;
use thiserror::Error;

use crate::graph::NodeId;

#[derive(Debug, Clone, Error)]
pub enum ValidationError {
    #[error("duplicate node id `{0}`")]
    DuplicateNodeId(NodeId),

    #[error("node `{node}` references unknown node `{missing}`")]
    UnresolvedRef { node: NodeId, missing: NodeId },

    #[error("node `{node}` expected {expected} input, got {actual}")]
    WrongInputKind {
        node: NodeId,
        expected: &'static str,
        actual: &'static str,
    },

    #[error("strategy graph has a cycle through node `{0}`")]
    Cycle(NodeId),

    #[error("strategy has no `action` nodes — at least one is required")]
    NoActions,

    #[error("risk envelope invalid: {0}")]
    Risk(#[from] EnvelopeError),

    #[error("unsupported ir_version `{0}` — engine supports `1.x`")]
    UnsupportedVersion(String),
}

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("failed to parse strategy-graph JSON: {0}")]
    Parse(#[from] serde_json::Error),

    #[error(transparent)]
    Validation(#[from] ValidationError),
}
