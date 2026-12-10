use std::path::PathBuf;

use glitch_store::ArtifactStore;
use serde::{Deserialize, Serialize};

use crate::{Evaluation, GasObservation, Reject, ShadowGas};

#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    #[error(transparent)]
    Storage(#[from] glitch_store::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("The digest points to a different gas record type")]
    WrongRecordType,
    #[error("Cannot compare gas against a rejected evaluation: {0}")]
    RejectedEvaluation(Reject),
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationRecord {
    pub candidate_id: [u8; 32],
    pub evaluation: Evaluation,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationRecord {
    pub observation_id: [u8; 32],
    pub evaluation_digest: String,
    pub observation: GasObservation,
    pub traced_gas: u64,
    pub comparison: Result<ShadowGas, Reject>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Record {
    EvaluationV1(EvaluationRecord),
    ObservationV1(ObservationRecord),
}

/// Immutable gas records in a caller-owned, existing artifact directory.
/// The caller supplies stable IDs for the evaluated candidate and each observation.
pub struct GasLedger {
    artifacts: ArtifactStore,
}

impl GasLedger {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            artifacts: ArtifactStore::new(root),
        }
    }

    /// Retain the evaluation (including a rejection) and return its content digest.
    /// Submitting the same record again returns the same digest.
    pub fn record_evaluation(
        &self,
        candidate_id: [u8; 32],
        evaluation: Evaluation,
    ) -> Result<String, LedgerError> {
        self.put(&Record::EvaluationV1(EvaluationRecord {
            candidate_id,
            evaluation,
        }))
    }

    pub fn read_evaluation(&self, digest: &str) -> Result<EvaluationRecord, LedgerError> {
        match self.get(digest)? {
            Record::EvaluationV1(record) => Ok(record),
            Record::ObservationV1(_) => Err(LedgerError::WrongRecordType),
        }
    }

    /// Compare with the exact persisted quote, retaining even a metering rejection.
    pub fn observe(
        &self,
        observation_id: [u8; 32],
        evaluation_digest: &str,
        observation: GasObservation,
        traced_gas: u64,
    ) -> Result<String, LedgerError> {
        let quote = self
            .read_evaluation(evaluation_digest)?
            .evaluation
            .quote
            .map_err(LedgerError::RejectedEvaluation)?;
        self.put(&Record::ObservationV1(ObservationRecord {
            observation_id,
            evaluation_digest: evaluation_digest.to_owned(),
            observation,
            traced_gas,
            comparison: quote.observe(observation, traced_gas),
        }))
    }

    pub fn read_observation(&self, digest: &str) -> Result<ObservationRecord, LedgerError> {
        match self.get(digest)? {
            Record::ObservationV1(record) => Ok(record),
            Record::EvaluationV1(_) => Err(LedgerError::WrongRecordType),
        }
    }

    fn put(&self, record: &Record) -> Result<String, LedgerError> {
        Ok(self.artifacts.put(&serde_json::to_vec(record)?)?)
    }

    fn get(&self, digest: &str) -> Result<Record, LedgerError> {
        Ok(serde_json::from_slice(&self.artifacts.get(digest)?)?)
    }
}
