//! Offline lab storage for new records and content-addressed artifacts.

mod artifact;
mod registry;

pub use artifact::ArtifactStore;
pub use registry::{Record, Registry, Table};

use sha2::{Digest, Sha256};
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
    #[error("registry has SQLite sidecars; an immutable reader requires a settled snapshot")]
    UnsettledSnapshot,
    #[error("cannot represent this path as a SQLite file URI")]
    InvalidPath,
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
    #[error("registry identities require a JSON object")]
    InvalidIdentity,
}

fn sha256(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        for nibble in [byte >> 4, byte & 15] {
            let digit = if nibble < 10 {
                b'0' + nibble
            } else {
                b'a' + (nibble - 10)
            };
            hex.push(char::from(digit));
        }
    }
    hex
}
