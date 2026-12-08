//! Durable local registrations in the append-only research registry.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    ops::Range,
    path::{self, Path, PathBuf},
};

use glitch_canon::{Strict, sha256_reader};
use glitch_data::pm_archive::{
    self, Archive, Asset, BookResolution, KnownGaps, Provenance, TwapCoverage,
};
use glitch_store::{Record, Registry, Table};
use serde::{Deserialize, Serialize};

use crate::evidence::DatasetEvidence;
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
    #[error(transparent)]
    Archive(#[from] pm_archive::Error),
    #[error("use verified archive registration for Polymarket archives")]
    ArchiveRequired,
    #[error("requested archive schema version does not match the manifest")]
    ArchiveVersion,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archive: Option<ArchiveMetadata>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveMetadata {
    provenance: Provenance,
    families: Vec<FamilyCount>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FamilyCount {
    pub asset: Asset,
    pub interval_seconds: u64,
    pub settlement_rule: String,
    pub contracts: usize,
}

impl ArchiveMetadata {
    pub fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    pub fn families(&self) -> &[FamilyCount] {
        &self.families
    }

    pub fn pre_twap(&self) -> bool {
        self.provenance
            .regimes
            .iter()
            .any(|regime| regime.twap == TwapCoverage::PreTwap)
    }

    /// Local v1 archives cannot establish when all evaluated records were received.
    pub fn evidence(&self) -> DatasetEvidence {
        if self.pre_twap() {
            DatasetEvidence::PreTwapArchive
        } else {
            DatasetEvidence::Unverified
        }
    }

    pub fn coarse(&self) -> bool {
        self.provenance.book_resolution == BookResolution::Coarse
    }

    fn from_archive(archive: &Archive) -> Self {
        let mut counts = BTreeMap::new();
        for contract in &archive.records().contracts {
            *counts
                .entry((
                    contract.asset,
                    contract.interval_seconds,
                    contract.oracle.clone(),
                ))
                .or_insert(0) += 1;
        }
        let families = counts
            .into_iter()
            .map(
                |((asset, interval_seconds, settlement_rule), contracts)| FamilyCount {
                    asset,
                    interval_seconds,
                    settlement_rule,
                    contracts,
                },
            )
            .collect();
        Self {
            provenance: archive.provenance().clone(),
            families,
        }
    }

    fn gaps(&self) -> Option<Vec<Range<u64>>> {
        match &self.provenance.known_gaps {
            KnownGaps::Unavailable => None,
            KnownGaps::Documented { windows } => Some(
                windows
                    .iter()
                    .map(|window| window.start_ms..window.end_ms)
                    .collect(),
            ),
        }
    }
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

    pub fn archive(&self) -> Option<&ArchiveMetadata> {
        self.archive.as_ref()
    }

    fn from_row(row: Record) -> Result<Self, Error> {
        let entry: Self = Strict::decode(row.payload_json.as_bytes())?;
        let expected_id = match entry.archive() {
            Some(metadata) => {
                if entry.kind != Kind::PmArchive
                    || metadata.provenance.sha256 != entry.record.content_sha256()
                    || metadata.provenance.byte_count != entry.size
                    || (metadata.provenance.coverage.start_ms..metadata.provenance.coverage.end_ms)
                        != entry.record.coverage_ms()
                    || metadata.gaps() != entry.gaps
                {
                    return Err(Error::InvalidEntry);
                }
                archive_id(entry.record.provenance_sha256())
            }
            None if entry.gaps.is_none() => dataset_id(entry.record.content_sha256()),
            None => return Err(Error::InvalidEntry),
        };
        if entry.identity != expected_id
            || entry.record.id() != entry.identity
            || entry.registered_ms != row.created_at_ms
            || !entry.data_path.is_absolute()
            || !entry.provenance_path.is_absolute()
            || !entry.pre_framework_inspected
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
        if kind == Kind::PmArchive {
            return Err(Error::ArchiveRequired);
        }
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
            archive: None,
            identity,
        };
        Self::append(registry, &entry)
    }

    /// Register the verified manifest and the exact payload it pins.
    pub fn register_archive(
        registry: &mut Registry,
        registered_ms: i64,
        data_path: &Path,
        provenance_path: &Path,
        schema_version: u32,
        manifest_sha256: &str,
    ) -> Result<Entry, Error> {
        let data_path = absolute(data_path)?;
        let provenance_path = absolute(provenance_path)?;
        let archive = pm_archive::load(&data_path, &provenance_path, manifest_sha256)?;
        let provenance = archive.provenance();
        if provenance.schema_version != schema_version {
            return Err(Error::ArchiveVersion);
        }
        let identity = archive_id(archive.manifest_sha256());
        let record = DatasetRecord::try_from(RecordFields {
            content_sha256: provenance.sha256.clone(),
            provenance_sha256: archive.manifest_sha256().into(),
            coverage_start_ms: provenance.coverage.start_ms,
            coverage_end_ms: provenance.coverage.end_ms,
            id: identity.clone(),
        })
        .map_err(|_| Error::InvalidEntry)?;
        let metadata = ArchiveMetadata::from_archive(&archive);
        Self::append(
            registry,
            &Entry {
                identity,
                record,
                kind: Kind::PmArchive,
                data_path,
                provenance_path,
                size: provenance.byte_count,
                registered_ms,
                pre_framework_inspected: true,
                gaps: metadata.gaps(),
                archive: Some(metadata),
            },
        )
    }

    pub fn open_archive(&self, id: &str) -> Result<Archive, Error> {
        let entry = self.coverage(id)?;
        let metadata = entry.archive().ok_or(Error::ArchiveRequired)?;
        let archive = pm_archive::load(
            &entry.data_path,
            &entry.provenance_path,
            entry.record.provenance_sha256(),
        )?;
        if ArchiveMetadata::from_archive(&archive) != *metadata {
            return Err(Error::InvalidEntry);
        }
        Ok(archive)
    }

    fn append(registry: &mut Registry, entry: &Entry) -> Result<Entry, Error> {
        let row = registry.get_or_append(
            Table::Datasets,
            entry.registered_ms,
            &entry.identity,
            &serde_json::to_value(entry)?,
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

    pub(crate) fn entries(&self) -> Result<BTreeMap<String, Entry>, Error> {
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

fn archive_id(manifest_sha256: &str) -> String {
    format!("pm-sha256-{manifest_sha256}")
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
