//! Local dataset registration and immutable research snapshot manifests.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub mod compare;
pub mod evidence;
pub mod legacy;
mod runner;
pub mod study;
pub use glitch_stats::validation::Interval as LabelInterval;
pub mod tearsheet;
pub use runner::{
    Cell, CellInput, DatasetFiles, Outcome, StudyError, declare_study, run_new_study, run_study,
};

#[cfg(test)]
mod tests;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("dataset id already registered or selected: {0}")]
    DuplicateId(String),
    #[error("dataset id not found: {0}")]
    UnknownId(String),
    #[error("a snapshot needs at least one dataset")]
    EmptySnapshot,
    #[error("local file does not exist: {0}")]
    MissingFile(PathBuf),
    #[error("path does not refer to a regular file: {0}")]
    NotRegularFile(PathBuf),
    #[error("could not read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("SHA-256 mismatch for {path}: expected {expected}, got {actual}")]
    HashMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
}

/// Metadata for one byte-addressed dataset and a separate, verbatim provenance file.
/// Coverage is caller-declared and uses a half-open Unix millisecond interval.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "RecordFields")]
pub struct DatasetRecord(RecordFields);

// Keep fields in lexical order for deterministic encoding of snapshot format v1.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct RecordFields {
    content_sha256: String,
    coverage_end_ms: u64,
    coverage_start_ms: u64,
    id: String,
    provenance_sha256: String,
}

impl TryFrom<RecordFields> for DatasetRecord {
    type Error = &'static str;

    fn try_from(fields: RecordFields) -> Result<Self, Self::Error> {
        if fields.id.is_empty()
            || !fields
                .id
                .bytes()
                .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'-' | b'_' | b'.'))
        {
            return Err(
                "dataset id must contain only ASCII letters, digits, dot, dash or underscore",
            );
        }
        if fields.coverage_start_ms >= fields.coverage_end_ms {
            return Err("dataset coverage start must precede its end");
        }
        for digest in [&fields.content_sha256, &fields.provenance_sha256] {
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|value| matches!(value, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Err("SHA-256 must contain exactly 64 lowercase hexadecimal digits");
            }
        }
        Ok(Self(fields))
    }
}

impl DatasetRecord {
    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn content_sha256(&self) -> &str {
        &self.0.content_sha256
    }

    pub fn provenance_sha256(&self) -> &str {
        &self.0.provenance_sha256
    }

    pub fn coverage_ms(&self) -> std::ops::Range<u64> {
        self.0.coverage_start_ms..self.0.coverage_end_ms
    }

    fn verify(&self, data: &Path, provenance: &Path) -> Result<(), CatalogError> {
        verify_file(data, self.content_sha256())?;
        verify_file(provenance, self.provenance_sha256())
    }
}

/// A process-local, append-only catalog. Paths are supplied for verification
/// and kept out of the portable manifest.
#[derive(Debug, Default)]
pub struct DatasetCatalog {
    records: BTreeMap<String, DatasetRecord>,
}

impl DatasetCatalog {
    pub fn register(
        &mut self,
        record: DatasetRecord,
        data: &Path,
        provenance: &Path,
    ) -> Result<(), CatalogError> {
        if self.records.contains_key(record.id()) {
            return Err(CatalogError::DuplicateId(record.id().to_owned()));
        }
        record.verify(data, provenance)?;
        self.records.insert(record.id().to_owned(), record);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&DatasetRecord> {
        self.records.get(id)
    }

    /// Check locally supplied bytes again before using a registered dataset.
    pub fn verify(&self, id: &str, data: &Path, provenance: &Path) -> Result<(), CatalogError> {
        self.require(id)?.verify(data, provenance)
    }

    pub fn snapshot<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<DatasetSnapshot, CatalogError> {
        let mut selected = BTreeSet::new();
        for id in ids {
            if !selected.insert(id) {
                return Err(CatalogError::DuplicateId(id.to_owned()));
            }
        }
        if selected.is_empty() {
            return Err(CatalogError::EmptySnapshot);
        }
        let records = selected
            .into_iter()
            .map(|id| self.require(id).cloned())
            .collect::<Result<_, _>>()?;
        Ok(DatasetSnapshot { records })
    }

    fn require(&self, id: &str) -> Result<&DatasetRecord, CatalogError> {
        self.get(id)
            .ok_or_else(|| CatalogError::UnknownId(id.to_owned()))
    }
}

#[derive(Clone, Debug)]
pub struct DatasetSnapshot {
    records: Vec<DatasetRecord>,
}

impl DatasetSnapshot {
    pub fn records(&self) -> &[DatasetRecord] {
        &self.records
    }

    /// Format v1 uses compact JSON with lexically sorted keys and dataset IDs.
    #[allow(clippy::expect_used)]
    pub fn canonical_json(&self) -> Vec<u8> {
        #[derive(Serialize)]
        struct Manifest<'a> {
            datasets: &'a [DatasetRecord],
            version: u8,
        }

        // All fields are bounded JSON primitives, with no custom serializers.
        serde_json::to_vec(&Manifest {
            datasets: &self.records,
            version: 1,
        })
        .expect("dataset manifest is serializable")
    }

    pub fn sha256(&self) -> String {
        hex_digest(Sha256::digest(self.canonical_json()).as_slice())
    }
}

fn verify_file(path: &Path, expected: &str) -> Result<(), CatalogError> {
    let read_error = |source: io::Error| match source.kind() {
        io::ErrorKind::NotFound => CatalogError::MissingFile(path.to_owned()),
        _ => CatalogError::Read {
            path: path.to_owned(),
            source,
        },
    };
    if !fs::metadata(path).map_err(read_error)?.is_file() {
        return Err(CatalogError::NotRegularFile(path.to_owned()));
    }
    let mut file = File::open(path).map_err(read_error)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let count = file.read(&mut buffer).map_err(read_error)?;
        if count == 0 {
            break;
        }
        digest.update(buffer.split_at(count).0);
    }
    let actual = hex_digest(digest.finalize().as_slice());
    if actual != expected {
        return Err(CatalogError::HashMismatch {
            path: path.to_owned(),
            expected: expected.to_owned(),
            actual,
        });
    }
    Ok(())
}

#[allow(clippy::expect_used)]
fn hex_digest(digest: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut hex = String::with_capacity(64);
    for byte in digest {
        write!(hex, "{byte:02x}").expect("writing to a String is infallible");
    }
    hex
}

pub mod viewer;
