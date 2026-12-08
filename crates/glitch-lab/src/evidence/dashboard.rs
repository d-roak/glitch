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

pub fn import(
    registry: &mut Registry,
    at_ms: i64,
    attempts: Vec<Attempt>,
) -> Result<(Vec<u32>, glitch_store::Record), Error> {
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
        let mut numbers = Vec::new();
        for Attempt {
            identity,
            strategy_id,
            provenance,
            outcome,
            start,
            claim_owner,
        } in attempts
        {
            if let Some(run) = existing.get(&identity) {
                if run.get("strategy_id").and_then(Value::as_str) != Some(strategy_id.as_str())
                    || run.get("provenance") != Some(&provenance)
                {
                    return Err(Error::ConflictingTrial);
                }
                let number = run
                    .get("trial_number")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or(Error::InvalidIdentity)?;
                numbers.push(number);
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
                numbers.push(count);
            }
            if start {
                let owner = claim_owner.as_ref().ok_or(Error::InvalidIdentity)?;
                if outcome.is_some()
                    || outcomes.contains_key(&identity)
                    || claimed.contains_key(&identity)
                {
                    return Err(Error::ConflictingTrial);
                }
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
            if let Some(outcome) = outcome {
                if let Some(owner) = claimed.get(&identity)
                    && Some(owner) != claim_owner.as_ref()
                {
                    return Err(Error::ConflictingTrial);
                }
                if let Some(previous) = outcomes.get(identity.as_str()) {
                    if previous != &outcome {
                        return Err(Error::ConflictingTrial);
                    }
                } else {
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
        }
        Ok((numbers, additions))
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
