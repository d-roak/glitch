//! Publish frozen declarations without starting a run or reading market data.

use std::{num::TryFromIntError, path::Path, time::SystemTime};

use glitch_canon::{Clock, FixedClock, Strict};
use glitch_store::{ArtifactStore, Registry, Table};
use serde::{Deserialize, Serialize};

use crate::study::StudyDeclaration;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Store(#[from] glitch_store::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("declaration clock is out of range")]
    Clock(#[from] TryFromIntError),
    #[error(transparent)]
    Time(#[from] std::time::SystemTimeError),
    #[error(transparent)]
    Study(#[from] crate::study::StudyError),
    #[error("published declaration does not match registry identity {0}")]
    PublicationMismatch(String),
    #[error("study {0} has no published declaration")]
    UnknownStudy(String),
    #[error("study {0} already has a different declaration; use a new study id")]
    StudyIdInUse(String),
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    identity: String,
    declaration_sha256: String,
}

/// Return the original publication timestamp on an identical retry. The artifact
/// is written first so every committed registry reference has durable bytes.
pub fn publish(
    registry: &Path,
    artifacts: &ArtifactStore,
    study: &StudyDeclaration,
    clock: &impl Clock,
) -> Result<i64, Error> {
    let now = i64::try_from(clock.wall_ms())?;
    let publication = Publication {
        identity: format!("study_declaration:{}", study.id()),
        declaration_sha256: study.sha256().to_owned(),
    };
    artifacts.put(study.canonical_json().as_bytes())?;
    let row = Registry::open_rw(registry)?.get_or_append(
        Table::Artifacts,
        now,
        &publication.identity,
        &serde_json::to_value(&publication)?,
    )?;
    let stored: Publication = Strict::decode(row.payload_json.as_bytes())?;
    if stored != publication {
        return Err(Error::StudyIdInUse(study.id().to_owned()));
    }
    Ok(row.created_at_ms)
}

/// Read or verify declarations published through this module. The artifact table
/// also holds records belonging to other Lab subsystems.
pub(crate) fn load_published(
    registry: &Registry,
    artifacts: &ArtifactStore,
    study_id: Option<&str>,
) -> Result<Vec<StudyDeclaration>, Error> {
    let identity = study_id.map(|id| format!("study_declaration:{id}"));
    let mut studies = Vec::new();
    for row in registry.records(Table::Artifacts)? {
        let value: serde_json::Value = Strict::decode(row.payload_json.as_bytes())?;
        let Some(key) = value.get("identity").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if !key.starts_with("study_declaration:")
            || identity.as_deref().is_some_and(|expected| key != expected)
        {
            continue;
        }
        let publication: Publication = Strict::decode(row.payload_json.as_bytes())?;
        let bytes = artifacts.get(&publication.declaration_sha256)?;
        let study = StudyDeclaration::from_json(&bytes)?;
        if key != format!("study_declaration:{}", study.id())
            || bytes != study.canonical_json().as_bytes()
            || studies
                .iter()
                .any(|other: &StudyDeclaration| other.id() == study.id())
        {
            return Err(Error::PublicationMismatch(key.to_owned()));
        }
        studies.push(study);
    }
    if let Some(id) = study_id
        && studies.is_empty()
    {
        return Err(Error::UnknownStudy(id.to_owned()));
    }
    Ok(studies)
}

pub fn publish_now(
    registry: &Path,
    artifacts: &ArtifactStore,
    study: &StudyDeclaration,
) -> Result<i64, Error> {
    let clock = FixedClock {
        wall_ms: u64::try_from(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_millis(),
        )?,
        monotonic_ms: 0,
    };
    publish(registry, artifacts, study, &clock)
}
