//! Evidence records for offline research.

mod ideas;
mod inspection;
mod sharpe;
pub(crate) mod trials;

pub use ideas::Idea;
pub use inspection::{Access, InspectionLedger, Window};
pub use trials::{TrialLedger, TrialOutcome};
pub(crate) use trials::{append_gate, reserve_gate};

#[derive(Debug, thiserror::Error)]
pub enum EvidenceError {
    #[error(transparent)]
    Storage(#[from] glitch_store::Error),
    #[error(transparent)]
    Study(#[from] crate::study::StudyError),
    #[error("invalid window: expected a source identity and a nonempty half-open interval")]
    InvalidWindow,
    #[error("an overlapping holdout has already been sealed")]
    AlreadySealed,
    #[error("the window overlaps previously inspected data")]
    PreviouslyInspected,
    #[error("the window overlaps a sealed holdout")]
    Sealed,
    #[error("only the configured owner may unseal a holdout")]
    OwnerRequired,
    #[error("no exact seal exists for this window")]
    UnknownSeal,
    #[error("the holdout was already unsealed")]
    AlreadyUnsealed,
    #[error("the holdout was already read")]
    AlreadyRead,
    #[error("declaration already tested or reserved for testing")]
    AlreadyTested,
    #[error("idea ID or declaration is already journaled, or its declaration was already tested")]
    DuplicateIdea,
    #[error("idea requires a run, ID, hypothesis, rationale and failure mode")]
    InvalidIdea,
    #[error("idea requires a valid proposer model and cutoff matching the gate declaration")]
    InvalidProposer,
    #[error("unknown trial cell")]
    UnknownCell,
    #[error("trial cell already has a result")]
    DuplicateCell,
    #[error("{0} declared trial cells have no result")]
    MissingCells(usize),
    #[error(
        "expected a nonempty contiguous return series and exact round-trippable net return decimals at or above -1"
    )]
    InvalidDailyReturns,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Badge {
    Stale,
    Exploratory,
    Prospective,
    Synthetic,
}

/// Supply a holdout start only for a successful, ledgered holdout access.
/// Times are milliseconds since the Unix epoch.
pub fn badge(
    recorded_code_hash: &str,
    current_code_hash: &str,
    synthetic: bool,
    holdout_start_ms: Option<u64>,
    frozen_at_ms: u64,
) -> (Badge, &'static str) {
    if recorded_code_hash.is_empty() || recorded_code_hash != current_code_hash {
        return (
            Badge::Stale,
            "recorded code identity is missing or differs from current code",
        );
    }
    if synthetic {
        return (
            Badge::Synthetic,
            "synthetic inputs establish diagnostics only",
        );
    }
    if holdout_start_ms.is_some_and(|start| start > frozen_at_ms) {
        return (
            Badge::Prospective,
            "sealed holdout begins after declaration freeze",
        );
    }
    (
        Badge::Exploratory,
        "no sealed holdout beginning after freeze",
    )
}
