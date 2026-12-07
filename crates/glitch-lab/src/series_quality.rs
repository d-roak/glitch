use std::{fs, io, path::Path};

use glitch_data::archived_series::{Quarantine, ValidatedArchive};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Finding {
    Validated {
        source_sha256: String,
        instrument_count: usize,
    },
    Quarantined(Quarantine),
}

#[derive(Debug, Serialize)]
pub struct Report {
    schema_version: u32,
    live_eligible: bool,
    #[serde(flatten)]
    finding: Finding,
}

impl Report {
    pub fn read(path: &Path) -> io::Result<Self> {
        let finding = match ValidatedArchive::from_json(&fs::read(path)?) {
            Ok(archive) => Finding::Validated {
                source_sha256: archive.source_sha256().into(),
                instrument_count: archive.instrument_count(),
            },
            Err(failure) => Finding::Quarantined(failure),
        };
        Ok(Self {
            schema_version: 1,
            live_eligible: false,
            finding,
        })
    }

    pub fn is_quarantined(&self) -> bool {
        matches!(self.finding, Finding::Quarantined(_))
    }
}
