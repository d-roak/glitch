//! Dashboard attempts share the gate ledger without becoming gate declarations.

use glitch_store::{Error, Registry, Table, TrialAppend};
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

pub fn strategy_evidence(
    registry: &Registry,
    strategy: &str,
    include_ledger: bool,
) -> Result<Value, Error> {
    let ledger = registry.records(Table::LedgerEntries)?;
    let entries = all_entries(&ledger)?;
    let mut runs = Vec::new();
    let mut identities = std::collections::BTreeSet::new();
    let outcomes = terminal_outcomes(&entries);
    for row in registry.records(Table::Runs)? {
        let payload: Value = serde_json::from_str(&row.payload_json)?;
        if payload.get("strategy_id").and_then(Value::as_str) == Some(strategy) {
            let identity = payload.get("identity").and_then(Value::as_str);
            if let Some(identity) = identity {
                identities.insert(identity.to_owned());
            }
            runs.push(json!({
                "id": row.id.to_string(),
                "payload_sha256": row.payload_sha256,
                "outcome": identity.and_then(|id| outcomes.get(id)),
                "run": payload,
            }));
        }
    }
    let total = trial_count(&entries)?;
    if include_ledger {
        let mut linked = Vec::new();
        for (row, entry) in ledger.iter().zip(&entries) {
            if identities.contains(&entry.declaration_sha256) {
                linked.push(json!({
                    "id": row.id.to_string(),
                    "payload_json": row.payload_json,
                    "payload_sha256": row.payload_sha256,
                }));
            }
        }
        return Ok(json!({"runs": runs, "n_trials_to_date": total, "ledger": linked}));
    }
    Ok(json!({"runs": runs, "n_trials_to_date": total}))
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
