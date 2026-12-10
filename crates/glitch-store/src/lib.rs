//! Offline lab storage for new records and content-addressed artifacts.

mod artifact;
mod registry;

pub use artifact::ArtifactStore;
pub use registry::{Record, Registry, Table, TrialAppend};

use glitch_canon::sha256_hex as sha256;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("foreign SQLite database (application_id {0})")]
    ForeignRegistry(i32),
    #[error("unsupported registry schema version {0}")]
    UnsupportedVersion(i32),
    #[error("SQLite schema does not match the lab registry")]
    InvalidRegistrySchema,
    #[error("registry snapshot source and destination must be in separate directories")]
    SnapshotDirectory,
    #[error("registry is busy; retry the snapshot export")]
    SnapshotBusy,
    #[error("registry has SQLite sidecars; an immutable reader requires a settled snapshot")]
    UnsettledSnapshot,
    #[error("cannot represent this path as a SQLite file URI")]
    InvalidPath,
    #[error("registry writer is locked: {0}")]
    WriterLocked(std::path::PathBuf),
    #[error("registry was opened read-only")]
    ReadOnly,
    #[error("registry table changed since the checkpoint; reload before resuming")]
    ChangedTail,
    #[error("expected 64 lowercase hexadecimal SHA-256 digits")]
    InvalidDigest,
    #[error("stored bytes do not match their SHA-256 digest")]
    DigestMismatch,
    #[error("JSON integer exceeds the interoperable JCS range; encode exact values as strings")]
    UnsafeInteger,
    #[error("identity already exists in the registry")]
    DuplicateIdentity,
    #[error("registry identities require a JSON object")]
    InvalidIdentity,
}
