//! Durable local registrations in the append-only research registry.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    ops::Range,
    path::{self, Path, PathBuf},
};

use glitch_canon::sha256_reader;
use glitch_store::{Record, Registry, Table};
use serde::{Deserialize, Serialize};

use crate::{CatalogError, DatasetRecord, DatasetSnapshot, RecordFields};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Store(#[from] glitch_store::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("dataset coverage start must precede its end")]
    InvalidCoverage,
    #[error("registry contains an invalid dataset entry")]
    InvalidEntry,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    HlCandles,
    HlTicks,
    HlObservations,
    HlWhaleCapture,
    PmArchive,
    Synthetic,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    identity: String,
    record: DatasetRecord,
    kind: Kind,
    data_path: PathBuf,
    provenance_path: PathBuf,
    size: u64,
    registered_ms: i64,
    pre_framework_inspected: bool,
    gaps: Option<Vec<Range<u64>>>,
}

impl Entry {
    pub fn record(&self) -> &DatasetRecord {
        &self.record
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn pre_framework_inspected(&self) -> bool {
        self.pre_framework_inspected
    }

    /// Missing gap evidence is distinct from a measured absence of gaps.
    pub fn gaps(&self) -> Option<&[Range<u64>]> {
        self.gaps.as_deref()
    }

    fn from_row(row: Record) -> Result<Self, Error> {
        let entry: Self = serde_json::from_str(&row.payload_json)?;
        if entry.identity != dataset_id(entry.record.content_sha256())
            || entry.record.id() != entry.identity
            || entry.registered_ms != row.created_at_ms
            || !entry.data_path.is_absolute()
            || !entry.provenance_path.is_absolute()
            || !entry.pre_framework_inspected
            || entry.gaps.is_some()
        {
            return Err(Error::InvalidEntry);
        }
        Ok(entry)
    }
}

pub struct Catalog<'a> {
    registry: &'a Registry,
}

impl<'a> Catalog<'a> {
    pub fn new(registry: &'a Registry) -> Self {
        Self { registry }
    }

    /// Register opaque local bytes and caller-declared coverage. The first
    /// registration for a content digest retains its provenance and path hints.
    pub fn register(
        registry: &mut Registry,
        registered_ms: i64,
        kind: Kind,
        data_path: &Path,
        provenance_path: &Path,
        coverage: Range<u64>,
    ) -> Result<Entry, Error> {
        if coverage.is_empty() {
            return Err(Error::InvalidCoverage);
        }
        let data_path = absolute(data_path)?;
        let provenance_path = absolute(provenance_path)?;
        let (content_sha256, size) = hash_file(&data_path)?;
        let (provenance_sha256, _) = hash_file(&provenance_path)?;
        let identity = dataset_id(&content_sha256);
        let record = DatasetRecord::try_from(RecordFields {
            content_sha256,
            provenance_sha256,
            coverage_start_ms: coverage.start,
            coverage_end_ms: coverage.end,
            id: identity.clone(),
        })
        .map_err(|_| Error::InvalidEntry)?;
        let entry = Entry {
            record,
            kind,
            data_path,
            provenance_path,
            size,
            registered_ms,
            pre_framework_inspected: true,
            gaps: None,
            identity,
        };
        let row = registry.get_or_append(
            Table::Datasets,
            registered_ms,
            &entry.identity,
            &serde_json::to_value(&entry)?,
        )?;
        Entry::from_row(row)
    }

    pub fn coverage(&self, id: &str) -> Result<Entry, Error> {
        self.entries()?
            .remove(id)
            .ok_or_else(|| CatalogError::UnknownId(id.into()).into())
    }

    /// Recheck both local files before producing the existing version 1
    /// manifest. Paths and registration time do not enter snapshot identity.
    pub fn verified_snapshot<'id>(
        &self,
        ids: impl IntoIterator<Item = &'id str>,
    ) -> Result<DatasetSnapshot, Error> {
        let mut entries = self.entries()?;
        let mut selected = BTreeMap::new();
        for id in ids {
            if selected.contains_key(id) {
                return Err(CatalogError::DuplicateId(id.into()).into());
            }
            let entry = entries
                .remove(id)
                .ok_or_else(|| CatalogError::UnknownId(id.into()))?;
            entry
                .record
                .verify(&entry.data_path, &entry.provenance_path)?;
            selected.insert(id, entry.record);
        }
        if selected.is_empty() {
            return Err(CatalogError::EmptySnapshot.into());
        }
        Ok(DatasetSnapshot {
            records: selected.into_values().collect(),
        })
    }

    fn entries(&self) -> Result<BTreeMap<String, Entry>, Error> {
        let mut entries = BTreeMap::new();
        for row in self.registry.records(Table::Datasets)? {
            let entry = Entry::from_row(row)?;
            if entries.insert(entry.identity.clone(), entry).is_some() {
                return Err(Error::InvalidEntry);
            }
        }
        Ok(entries)
    }
}

fn dataset_id(content_sha256: &str) -> String {
    format!("sha256-{content_sha256}")
}

fn absolute(path: &Path) -> Result<PathBuf, CatalogError> {
    path::absolute(path).map_err(|source| CatalogError::Read {
        path: path.into(),
        source,
    })
}

pub(crate) fn hash_file(path: &Path) -> Result<(String, u64), CatalogError> {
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
    let file = File::open(path).map_err(read_error)?;
    sha256_reader(file).map_err(read_error)
}
