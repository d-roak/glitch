//! Publish frozen declarations without starting a run or reading market data.

use std::{num::TryFromIntError, path::Path};

use glitch_canon::{Clock, Strict};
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
