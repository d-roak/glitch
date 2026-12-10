//! Dashboard attempts share the gate ledger without becoming gate declarations.

use std::collections::BTreeSet;

use glitch_store::{Error, Record, Registry, Table, TrialAppend};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::trials::{Entry, Event, all_entries, trial_count};

pub(crate) const KIND: &str = "dashboard_backtest";

pub struct Attempt {
    pub identity: String,
    pub strategy_id: String,
    pub provenance: Value,
    pub outcome: Option<Value>,
    pub start: bool,
    pub claim_owner: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ImportResult {
    Recorded(u32),
    Refused,
}

pub fn import(
    registry: &mut Registry,
    at_ms: i64,
    attempts: Vec<Attempt>,
) -> Result<(Vec<ImportResult>, glitch_store::Record), Error> {
    registry.append_trial_runs(at_ms, |ledger, runs| {
        let entries = all_entries(&ledger)?;
        let mut count = trial_count(&entries)?;
        let mut outcomes = terminal_outcomes(&entries)
            .into_iter()
            .map(|(id, outcome)| (id.to_owned(), outcome.clone()))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut claimed: std::collections::BTreeMap<_, _> = entries
            .iter()
            .filter_map(|entry| match &entry.event {
                Event::DashboardClaimed { owner } => {
                    Some((entry.declaration_sha256.clone(), owner.clone()))
                }
                _ => None,
            })
            .collect();
        let mut existing = std::collections::BTreeMap::new();
        for row in runs {
            let payload: Value = serde_json::from_str(&row.payload_json)?;
            if payload.get("kind").and_then(Value::as_str) == Some(KIND) {
                let identity = payload
                    .get("identity")
                    .and_then(Value::as_str)
                    .ok_or(Error::InvalidIdentity)?
                    .to_owned();
                if existing.insert(identity, payload).is_some() {
                    return Err(Error::DuplicateIdentity);
                }
            }
        }
        let mut additions = Vec::new();
        let mut results = Vec::new();
        for Attempt {
            identity,
            strategy_id,
            provenance,
            outcome,
            start,
            claim_owner,
        } in attempts
        {
            let existing_run = existing.get(&identity);
            let previous_outcome = outcomes.get(&identity);
            let owner = claimed.get(&identity);
            let mismatched_run = existing_run.is_some_and(|run| {
                run.get("strategy_id").and_then(Value::as_str) != Some(strategy_id.as_str())
                    || run.get("provenance") != Some(&provenance)
            });
            let mismatched_outcome = outcome.as_ref().is_some_and(|outcome| {
                if let Some(previous) = previous_outcome {
                    previous != outcome
                } else {
                    owner.is_some() && owner != claim_owner.as_ref()
                }
            });
            if mismatched_run
                || mismatched_outcome
                || (start && (outcome.is_some() || previous_outcome.is_some() || owner.is_some()))
            {
                results.push(ImportResult::Refused);
                continue;
            }

            let number = if let Some(run) = existing_run {
                run.get("trial_number")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or(Error::InvalidIdentity)?
            } else {
                count = count.checked_add(1).ok_or(Error::InvalidIdentity)?;
                let run = json!({
                    "kind": KIND, "identity": identity, "strategy_id": strategy_id,
                    "trial_number": count, "provenance": provenance, "live_eligible": false,
                });
                let ledger = serde_json::to_value(Entry {
                    declaration_sha256: identity.clone(),
                    event: Event::DashboardStarted {
                        strategy_id: strategy_id.clone(),
                        trial_number: count,
                    },
                })?;
                existing.insert(identity.clone(), run.clone());
                additions.push(TrialAppend {
                    ledger,
                    run: Some(run),
                });
                count
            };
            results.push(ImportResult::Recorded(number));
            if start {
                let owner = claim_owner.as_ref().ok_or(Error::InvalidIdentity)?;
                claimed.insert(identity.clone(), owner.clone());
                additions.push(TrialAppend {
                    ledger: serde_json::to_value(Entry {
                        declaration_sha256: identity.clone(),
                        event: Event::DashboardClaimed {
                            owner: owner.clone(),
                        },
                    })?,
                    run: None,
                });
            }
            if let Some(outcome) = outcome
                && previous_outcome.is_none()
            {
                outcomes.insert(identity.clone(), outcome.clone());
                let ledger = serde_json::to_value(Entry {
                    declaration_sha256: identity,
                    event: Event::DashboardFinished {
                        strategy_id,
                        outcome,
                    },
                })?;
                additions.push(TrialAppend { ledger, run: None });
            }
        }
        Ok((results, additions))
    })
}

pub fn total_trials(registry: &Registry) -> Result<u32, Error> {
    trial_count(&all_entries(&registry.records(Table::LedgerEntries)?)?)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkTarget {
    Run,
    Ledger,
    Inspection,
}

impl LinkTarget {
    fn table(self) -> Table {
        match self {
            Self::Run => Table::Runs,
            Self::Ledger => Table::LedgerEntries,
            Self::Inspection => Table::Inspections,
        }
    }
}

const LINK_PREFIX: &str = "strategy_evidence:";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StrategyLink {
    identity: String,
    strategy_id: String,
    target: LinkTarget,
    record_id: String,
    digest: String,
}

/// Associate an existing record without changing its bytes or trial count.
/// A ledger link applies to the whole declaration, including its funnel idea.
pub fn link_strategy(
    registry: &mut Registry,
    at_ms: i64,
    strategy_id: &str,
    target: LinkTarget,
    record_id: i64,
) -> Result<(), Error> {
    if strategy_id.is_empty()
        || strategy_id.len() > 80
        || !strategy_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(Error::InvalidIdentity);
    }
    let record = registry
        .get(target.table(), record_id)?
        .ok_or(Error::InvalidIdentity)?;
    let (digest, key) = match target {
        LinkTarget::Ledger => {
            let entry: Entry = serde_json::from_str(&record.payload_json)?;
            let digest = entry.declaration_sha256;
            let key = format!("ledger:{digest}");
            (digest, key)
        }
        LinkTarget::Run => (
            record.payload_sha256.clone(),
            format!("run:{record_id}:{}", record.payload_sha256),
        ),
        LinkTarget::Inspection => (
            record.payload_sha256.clone(),
            format!("inspection:{record_id}:{}", record.payload_sha256),
        ),
    };
    let link = StrategyLink {
        identity: format!("{LINK_PREFIX}{strategy_id}:{key}"),
        strategy_id: strategy_id.into(),
        target,
        record_id: record_id.to_string(),
        digest,
    };
    registry.get_or_append(
        Table::Artifacts,
        at_ms,
        &link.identity,
        &serde_json::to_value(&link)?,
    )?;
    Ok(())
}

fn strategy_links(registry: &Registry, strategy: &str) -> Result<Vec<StrategyLink>, Error> {
    let prefix = format!("{LINK_PREFIX}{strategy}:");
    let mut links = Vec::new();
    for row in registry.records(Table::Artifacts)? {
        let payload: Value = serde_json::from_str(&row.payload_json)?;
        if payload
            .get("identity")
            .and_then(Value::as_str)
            .is_some_and(|id| id.starts_with(&prefix))
        {
            links.push(serde_json::from_value(payload)?);
        }
    }
    Ok(links)
}

fn evidence_record(row: &Record) -> Value {
    json!({
        "id": row.id.to_string(),
        "payload_json": row.payload_json,
        "payload_sha256": row.payload_sha256,
    })
}

pub fn strategy_evidence(
    registry: &Registry,
    strategy: &str,
    include_ledger: bool,
) -> Result<Value, Error> {
    let links = strategy_links(registry, strategy)?;
    let ledger = registry.records(Table::LedgerEntries)?;
    let entries = all_entries(&ledger)?;
    let mut runs = Vec::new();
    let mut identities = BTreeSet::new();
    let mut run_links = BTreeSet::new();
    let mut inspection_links = BTreeSet::new();
    for link in &links {
        match link.target {
            LinkTarget::Run => {
                run_links.insert((link.record_id.as_str(), link.digest.as_str()));
            }
            LinkTarget::Ledger => {
                identities.insert(link.digest.clone());
            }
            LinkTarget::Inspection => {
                inspection_links.insert((link.record_id.as_str(), link.digest.as_str()));
            }
        }
    }
    let outcomes = terminal_outcomes(&entries);
    for row in registry.records(Table::Runs)? {
        let payload: Value = serde_json::from_str(&row.payload_json)?;
        let id = row.id.to_string();
        if payload.get("strategy_id").and_then(Value::as_str) == Some(strategy)
            || run_links.contains(&(id.as_str(), row.payload_sha256.as_str()))
        {
            let identity = payload
                .get("kind")
                .filter(|kind| *kind == KIND)
                .and_then(|_| payload.get("identity"))
                .and_then(Value::as_str);
            if let Some(identity) = identity {
                identities.insert(identity.to_owned());
            }
            runs.push(json!({
                "id": id,
                "payload_sha256": row.payload_sha256,
                "outcome": identity.and_then(|id| outcomes.get(id)),
                "run": payload,
            }));
        }
    }
    let total = trial_count(&entries)?;
    if include_ledger {
        let mut linked = Vec::new();
        let mut ideas = Vec::new();
        for (row, entry) in ledger.iter().zip(&entries) {
            if identities.contains(&entry.declaration_sha256) {
                linked.push(evidence_record(row));
                if let Event::IdeaWritten { idea, .. } = &entry.event {
                    ideas.push(json!({
                        "idea": idea,
                        "declaration_sha256": entry.declaration_sha256,
                        "ledger_id": row.id.to_string(),
                    }));
                }
            }
        }
        let inspections: Vec<_> = registry
            .records(Table::Inspections)?
            .iter()
            .filter(|row| {
                inspection_links
                    .contains(&(row.id.to_string().as_str(), row.payload_sha256.as_str()))
            })
            .map(evidence_record)
            .collect();
        return Ok(json!({
            "runs": runs, "n_trials_to_date": total, "ledger": linked,
            "ideas": ideas, "inspections": inspections,
        }));
    }
    Ok(json!({ "runs": runs, "n_trials_to_date": total }))
}

pub(crate) fn terminal_outcomes(entries: &[Entry]) -> std::collections::BTreeMap<&str, &Value> {
    entries
        .iter()
        .filter_map(|entry| {
            if let Event::DashboardFinished { outcome, .. } = &entry.event {
                Some((entry.declaration_sha256.as_str(), outcome))
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn conflicting_attempt_does_not_skip_other_rows_in_the_batch() {
        let directory = tempfile::tempdir().unwrap();
        let mut registry = Registry::open_rw(&directory.path().join("registry.sqlite3")).unwrap();
        let attempt = |identity: &str, strategy: &str| Attempt {
            identity: identity.into(),
            strategy_id: strategy.into(),
            provenance: json!({"request_json": "{}"}),
            outcome: None,
            start: false,
            claim_owner: None,
        };
        import(&mut registry, 1, vec![attempt("first", "original")]).unwrap();
        let (results, _) = import(
            &mut registry,
            2,
            vec![
                attempt("second", "original"),
                attempt("first", "conflict"),
                attempt("third", "original"),
            ],
        )
        .unwrap();
        assert_eq!(
            results,
            vec![
                ImportResult::Recorded(2),
                ImportResult::Refused,
                ImportResult::Recorded(3)
            ],
        );
        assert_eq!(total_trials(&registry).unwrap(), 3);
    }
}
