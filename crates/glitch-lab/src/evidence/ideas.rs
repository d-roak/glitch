use glitch_store::{Registry, Table};
use serde::{Deserialize, Serialize};

use super::{
    EvidenceError,
    trials::{Entry, Event, all_entries, tested, trial_count},
};
use crate::study::StudyDeclaration;

/// Human-readable metadata and a cohort name shared by ideas in one run.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Idea {
    pub id: String,
    pub run: String,
    pub hypothesis: String,
    pub rationale: String,
    pub failure_mode: String,
    // Optional on decode so append-only records from older releases remain readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposer_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knowledge_cutoff: Option<u64>,
}

impl Idea {
    pub fn write(
        &self,
        study: &StudyDeclaration,
        registry: &mut Registry,
        at_ms: i64,
    ) -> Result<(), EvidenceError> {
        if [
            &self.id,
            &self.run,
            &self.hypothesis,
            &self.rationale,
            &self.failure_mode,
        ]
        .iter()
        .any(|value| value.trim().is_empty() || value.trim() != *value)
        {
            return Err(EvidenceError::InvalidIdea);
        }
        let gate = study.gate().ok_or(EvidenceError::InvalidProposer)?;
        if self.proposer_model.as_deref() != Some(gate.proposer_model.as_str())
            || self.knowledge_cutoff != Some(gate.knowledge_cutoff)
            || !gate.has_valid_proposer()
        {
            return Err(EvidenceError::InvalidProposer);
        }
        let digest = study.sha256();
        registry
            .append_checked(Table::LedgerEntries, at_ms, |records| {
                let entries = all_entries(&records)?;
                if entries.iter().any(|entry| match &entry.event {
                    Event::IdeaWritten { idea, .. } => {
                        entry.declaration_sha256 == digest || idea.id == self.id
                    }
                    event => entry.declaration_sha256 == digest && tested(event),
                }) {
                    return Err(glitch_store::Error::DuplicateIdentity);
                }
                Ok(serde_json::to_value(Entry {
                    declaration_sha256: digest.to_owned(),
                    event: Event::IdeaWritten {
                        idea: self.clone(),
                        inputs: serde_json::from_str(study.canonical_json())?,
                        n_trials_to_date: trial_count(&entries)?,
                    },
                })?)
            })
            .map_err(|error| match error {
                glitch_store::Error::DuplicateIdentity => EvidenceError::DuplicateIdea,
                error => error.into(),
            })?;
        Ok(())
    }
}
