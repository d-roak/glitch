//! Evidence records for offline research.

mod classification;
pub mod dashboard;
mod ideas;
mod inspection;
mod sharpe;
pub(crate) mod trials;

pub use classification::{Badge, DatasetEvidence, Evidence, RunEvidence, classify};
pub(crate) use classification::{archive_unverified, unverified};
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
