use std::path::Path;

use glitch_store::{Record, Registry, Table};
use serde::{Deserialize, Serialize};

use super::EvidenceError;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    source: String,
    start_ms: u64,
    end_ms: u64,
}

impl Window {
    /// Source must be stable across aliases and snapshots of the same stream.
    pub fn new(source: &str, start_ms: u64, end_ms: u64) -> Result<Self, EvidenceError> {
        if source.trim().is_empty()
            || source.trim() != source
            || start_ms >= end_ms
            || end_ms >= (1 << 53)
        {
            return Err(EvidenceError::InvalidWindow);
        }
        Ok(Self {
            source: source.to_owned(),
            start_ms,
            end_ms,
        })
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.source == other.source && self.start_ms < other.end_ms && other.start_ms < self.end_ms
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Exploratory,
    Holdout,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", tag = "operation", deny_unknown_fields)]
enum Operation {
    Seal,
    Unseal { actor: String },
    Read,
    ReadHoldout,
    ReadDevelopment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Sealed,
    Unsealed,
    Read(Access),
    DeniedAlreadySealed,
    DeniedPreviouslyInspected,
    DeniedSealed,
    DeniedOwnerRequired,
    DeniedUnknownSeal,
    DeniedAlreadyUnsealed,
    DeniedAlreadyRead,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Inspection {
    window: Window,
    operation: Operation,
    decision: Decision,
}

/// Registry-backed gate. Use one registry for a data universe. The embedding
/// process supplies trusted owner identity and calls read before accessing data.
pub struct InspectionLedger {
    registry: Registry,
    owner: String,
}

impl InspectionLedger {
    pub fn open(path: &Path, owner: &str) -> Result<Self, EvidenceError> {
        Ok(Self {
            registry: Registry::open_rw(path)?,
            owner: owner.to_owned(),
        })
    }

    pub fn events(&self) -> Result<Vec<Record>, EvidenceError> {
        Ok(self.registry.records(Table::Inspections)?)
    }

    pub fn seal(&mut self, window: &Window, at_ms: i64) -> Result<(), EvidenceError> {
        self.attempt(window, Operation::Seal, at_ms).map(|_| ())
    }

    pub fn unseal(
        &mut self,
        window: &Window,
        actor: &str,
        at_ms: i64,
    ) -> Result<(), EvidenceError> {
        self.attempt(
            window,
            Operation::Unseal {
                actor: actor.to_owned(),
            },
            at_ms,
        )
        .map(|_| ())
    }

    pub fn read(&mut self, window: &Window, at_ms: i64) -> Result<Access, EvidenceError> {
        self.attempt(window, Operation::Read, at_ms)
    }

    /// Consume an exact owner-unsealed holdout. An exploratory read is denied.
    pub(crate) fn read_holdout(
        &mut self,
        window: &Window,
        at_ms: i64,
    ) -> Result<(), EvidenceError> {
        self.attempt(window, Operation::ReadHoldout, at_ms)
            .map(|_| ())
    }

    pub(crate) fn read_development(
        &mut self,
        window: &Window,
        at_ms: i64,
    ) -> Result<(), EvidenceError> {
        self.attempt(window, Operation::ReadDevelopment, at_ms)
            .map(|_| ())
    }

    fn attempt(
        &mut self,
        window: &Window,
        operation: Operation,
        at_ms: i64,
    ) -> Result<Access, EvidenceError> {
        Window::new(&window.source, window.start_ms, window.end_ms)?;
        let payload = self
            .registry
            .append_checked(Table::Inspections, at_ms, |records| {
                let history: Vec<Inspection> = records
                    .iter()
                    .map(|record| serde_json::from_str(&record.payload_json))
                    .collect::<Result<_, _>>()?;
                let decision = decide(window, &operation, &self.owner, &history);
                Ok(serde_json::to_value(Inspection {
                    window: window.clone(),
                    operation,
                    decision,
                })?)
            })?;
        let event: Inspection =
            serde_json::from_value(payload).map_err(glitch_store::Error::from)?;
        match event.decision {
            Decision::Sealed | Decision::Unsealed => Ok(Access::Exploratory),
            Decision::Read(access) => Ok(access),
            Decision::DeniedAlreadySealed => Err(EvidenceError::AlreadySealed),
            Decision::DeniedPreviouslyInspected => Err(EvidenceError::PreviouslyInspected),
            Decision::DeniedSealed => Err(EvidenceError::Sealed),
            Decision::DeniedOwnerRequired => Err(EvidenceError::OwnerRequired),
            Decision::DeniedUnknownSeal => Err(EvidenceError::UnknownSeal),
            Decision::DeniedAlreadyUnsealed => Err(EvidenceError::AlreadyUnsealed),
            Decision::DeniedAlreadyRead => Err(EvidenceError::AlreadyRead),
        }
    }
}

fn decide(window: &Window, operation: &Operation, owner: &str, history: &[Inspection]) -> Decision {
    let sealed = history
        .iter()
        .find(|event| event.decision == Decision::Sealed && window.overlaps(&event.window));
    let exact_seal = sealed.is_some_and(|event| event.window == *window);
    let unsealed = history
        .iter()
        .any(|event| event.decision == Decision::Unsealed && event.window == *window);
    let consumed = history.iter().any(|event| {
        event.decision == Decision::Read(Access::Holdout) && window.overlaps(&event.window)
    });
    match operation {
        Operation::Seal if sealed.is_some() => Decision::DeniedAlreadySealed,
        Operation::Seal
            if history.iter().any(|event| {
                matches!(event.decision, Decision::Read(_)) && window.overlaps(&event.window)
            }) =>
        {
            Decision::DeniedPreviouslyInspected
        }
        Operation::Seal => Decision::Sealed,
        Operation::Unseal { actor } if owner.is_empty() || actor != owner => {
            Decision::DeniedOwnerRequired
        }
        Operation::Unseal { .. } if !exact_seal => Decision::DeniedUnknownSeal,
        Operation::Unseal { .. } if unsealed => Decision::DeniedAlreadyUnsealed,
        Operation::Unseal { .. } => Decision::Unsealed,
        Operation::Read | Operation::ReadHoldout | Operation::ReadDevelopment if consumed => {
            Decision::DeniedAlreadyRead
        }
        Operation::Read | Operation::ReadHoldout if exact_seal && unsealed => {
            Decision::Read(Access::Holdout)
        }
        Operation::Read | Operation::ReadHoldout | Operation::ReadDevelopment
            if sealed.is_some() =>
        {
            Decision::DeniedSealed
        }
        Operation::ReadHoldout => Decision::DeniedUnknownSeal,
        Operation::Read | Operation::ReadDevelopment => Decision::Read(Access::Exploratory),
    }
}
