//! Shared input and provenance for offline maker competition reports.

use std::{fs, io, path::Path};

use glitch_engine::maker_competition::{self, Report, Study};
use serde::Serialize;

pub struct Input {
    study: Study,
    input_sha256: String,
}

#[derive(Serialize)]
pub struct MakerReport<'a> {
    pub input_sha256: &'a str,
    #[serde(flatten)]
    pub sensitivity: Report<'a>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Engine(#[from] maker_competition::Error),
}

impl Input {
    pub fn read(path: &Path) -> Result<Self, Error> {
        let bytes = fs::read(path)?;
        Ok(Self {
            study: serde_json::from_slice(&bytes)?,
            input_sha256: glitch_canon::sha256_hex(&bytes),
        })
    }

    pub fn report(&self) -> Result<MakerReport<'_>, Error> {
        Ok(MakerReport {
            input_sha256: &self.input_sha256,
            sensitivity: maker_competition::evaluate(&self.study)?,
        })
    }
}
