use std::{collections::BTreeMap, path::Path};

use glitch_store::{ArtifactStore, Record, Registry, Table};
use serde::{Deserialize, Serialize};

use super::{
    EvidenceError,
    sharpe::{DailyReturns, report},
};
use crate::study::{Cell, StudyDeclaration, canonical_json};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialOutcome {
    Passed,
    Rejected,
    Failed,
    Unavailable,
    Untestable,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Recorded {
        cell: Cell,
        outcome: TrialOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        daily_returns: Option<DailyReturns>,
    },
    Gated {
        verdict: serde_json::Value,
    },
    UnknownCell {
        cell: Cell,
    },
    DuplicateCell {
        cell: Cell,
    },
    MissingCells {
        cells: Vec<Cell>,
    },
    Complete,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    declaration_sha256: String,
    event: Event,
}

pub struct TrialLedger<'a> {
    study: &'a StudyDeclaration,
    registry: Registry,
}

impl<'a> TrialLedger<'a> {
    /// Store the exact canonical declaration in the registry's artifact store
    /// before recording any results.
    pub fn open(
        path: &Path,
        artifacts: &ArtifactStore,
        study: &'a StudyDeclaration,
    ) -> Result<Self, EvidenceError> {
        let registry = Registry::open_rw(path)?;
        artifacts.put(study.canonical_json().as_bytes())?;
        Ok(Self { study, registry })
    }

    pub fn record(
        &mut self,
        cell: &Cell,
        outcome: TrialOutcome,
        at_ms: i64,
    ) -> Result<(), EvidenceError> {
        self.record_result(cell, outcome, None, at_ms)
    }

    /// Append the outcome and its exact, contiguous UTC-day net returns together.
    /// The first day is an integer offset from 1970-01-01. Use a single declared
    /// return window and cost case for the whole family.
    pub fn record_daily_returns(
        &mut self,
        cell: &Cell,
        outcome: TrialOutcome,
        first_utc_day: u32,
        net_returns: &[&str],
        at_ms: i64,
    ) -> Result<(), EvidenceError> {
        let series = DailyReturns::new(first_utc_day, net_returns)?;
        self.record_result(cell, outcome, Some(series), at_ms)
    }

    fn record_result(
        &mut self,
        cell: &Cell,
        outcome: TrialOutcome,
        daily_returns: Option<DailyReturns>,
        at_ms: i64,
    ) -> Result<(), EvidenceError> {
        let event = self.append(at_ms, |entries| {
            if self.study.cells().binary_search(cell).is_err() {
                Event::UnknownCell { cell: cell.clone() }
            } else if entries.iter().any(|entry| {
                matches!(
                    &entry.event, Event::Recorded { cell: existing, .. } if existing == cell
                )
            }) {
                Event::DuplicateCell { cell: cell.clone() }
            } else {
                Event::Recorded {
                    cell: cell.clone(),
                    outcome,
                    daily_returns,
                }
            }
        })?;
        match event {
            Event::UnknownCell { .. } => Err(EvidenceError::UnknownCell),
            Event::DuplicateCell { .. } => Err(EvidenceError::DuplicateCell),
            _ => Ok(()),
        }
    }

    /// Final exports require a result (including negative outcomes) for every cell.
    pub fn export_snapshot(&mut self, at_ms: i64) -> Result<String, EvidenceError> {
        let event = self.append(at_ms, |entries| {
            let outcomes = outcomes(entries);
            let missing: Vec<_> = self
                .study
                .cells()
                .iter()
                .filter(|cell| !outcomes.contains_key(*cell))
                .cloned()
                .collect();
            if missing.is_empty() {
                Event::Complete
            } else {
                Event::MissingCells { cells: missing }
            }
        })?;
        if let Event::MissingCells { cells } = event {
            return Err(EvidenceError::MissingCells(cells.len()));
        }
        self.audit_snapshot()
    }

    /// Also available after a rejected export, including pending cells and denials.
    pub fn audit_snapshot(&self) -> Result<String, EvidenceError> {
        #[derive(Serialize)]
        struct Row<'a> {
            cell: &'a Cell,
            outcome: Option<TrialOutcome>,
        }
        #[derive(Serialize)]
        struct Snapshot<'a> {
            version: u8,
            declaration_sha256: &'a str,
            raw_n: u32,
            inherited_trials: Option<u32>,
            complete: bool,
            rows: Vec<Row<'a>>,
            rejections: Vec<&'a Event>,
        }
        let entries = entries(
            self.registry.records(Table::LedgerEntries)?,
            self.study.sha256(),
        )
        .map_err(glitch_store::Error::from)?;
        let outcomes = outcomes(&entries);
        Ok(canonical_json(&Snapshot {
            version: 1,
            declaration_sha256: self.study.sha256(),
            raw_n: self.study.declared_trial_count(),
            inherited_trials: self.study.inherited_trial_count(),
            complete: outcomes.len() == self.study.cells().len(),
            rows: self
                .study
                .cells()
                .iter()
                .map(|cell| Row {
                    cell,
                    outcome: outcomes.get(cell).copied(),
                })
                .collect(),
            rejections: entries
                .iter()
                .map(|entry| &entry.event)
                .filter(|event| {
                    !matches!(
                        event,
                        Event::Recorded { .. } | Event::Gated { .. } | Event::Complete
                    )
                })
                .collect(),
        })?)
    }

    /// Compute diagnostics from all declared cells, preserving all outcomes.
    pub fn sharpe_report(&self) -> Result<String, EvidenceError> {
        let entries = entries(
            self.registry.records(Table::LedgerEntries)?,
            self.study.sha256(),
        )
        .map_err(glitch_store::Error::from)?;
        let results: BTreeMap<_, _> = entries
            .iter()
            .filter_map(|entry| match &entry.event {
                Event::Recorded {
                    cell,
                    outcome,
                    daily_returns,
                } => Some((cell, (*outcome, daily_returns.as_ref()))),
                _ => None,
            })
            .collect();
        report(self.study, results)
    }

    /// Open an existing registry without changing its ledger or artifacts.
    pub fn read_only(path: &Path, study: &'a StudyDeclaration) -> Result<Self, EvidenceError> {
        Ok(Self {
            study,
            registry: Registry::open_ro(path)?,
        })
    }

    fn append(
        &mut self,
        at_ms: i64,
        decide: impl FnOnce(&[Entry]) -> Event,
    ) -> Result<Event, EvidenceError> {
        let digest = self.study.sha256();
        let payload = self
            .registry
            .append_checked(Table::LedgerEntries, at_ms, |records| {
                let entries = entries(records, digest)?;
                Ok(serde_json::to_value(Entry {
                    declaration_sha256: digest.to_owned(),
                    event: decide(&entries),
                })?)
            })?;
        let entry: Entry = serde_json::from_value(payload).map_err(glitch_store::Error::from)?;
        Ok(entry.event)
    }
}

fn entries(records: Vec<Record>, digest: &str) -> serde_json::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for record in records {
        let entry: Entry = serde_json::from_str(&record.payload_json)?;
        if entry.declaration_sha256 == digest {
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn outcomes(entries: &[Entry]) -> BTreeMap<&Cell, TrialOutcome> {
    entries
        .iter()
        .filter_map(|entry| match &entry.event {
            Event::Recorded { cell, outcome, .. } => Some((cell, *outcome)),
            _ => None,
        })
        .collect()
}

/// Count recorded trials across the shared registry, including all gate verdicts.
pub(crate) fn append_gate(
    registry: &mut Registry,
    declaration_sha256: &str,
    at_ms: i64,
    verdict: impl FnOnce(u32) -> serde_json::Value,
) -> Result<serde_json::Value, glitch_store::Error> {
    let payload = registry.append_checked(Table::LedgerEntries, at_ms, |records| {
        let mut count = 1_u32;
        for record in records {
            let entry: Entry = serde_json::from_str(&record.payload_json)?;
            if matches!(entry.event, Event::Recorded { .. } | Event::Gated { .. }) {
                count = count
                    .checked_add(1)
                    .ok_or(glitch_store::Error::InvalidIdentity)?;
            }
        }
        Ok(serde_json::to_value(Entry {
            declaration_sha256: declaration_sha256.to_owned(),
            event: Event::Gated {
                verdict: verdict(count),
            },
        })?)
    })?;
    let entry: Entry = serde_json::from_value(payload)?;
    match entry.event {
        Event::Gated { verdict } => Ok(verdict),
        _ => Err(glitch_store::Error::InvalidIdentity),
    }
}
