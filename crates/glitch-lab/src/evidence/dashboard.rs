//! Dashboard attempts share the gate ledger without becoming gate declarations.

use glitch_store::{Error, Registry, Table, TrialAppend};
use serde_json::{Value, json};

use super::trials::{Entry, Event, all_entries, trial_count};

pub(crate) const KIND: &str = "dashboard_backtest";

pub fn reserve(
    registry: &mut Registry,
    identity: &str,
    strategy_id: &str,
    at_ms: i64,
    provenance: &Value,
) -> Result<u32, Error> {
    registry.append_trial_run(at_ms, |records| {
        let entries = all_entries(&records)?;
        if let Some(number) = entries.iter().find_map(|entry| match entry.event {
            Event::DashboardStarted { trial_number, .. }
                if entry.declaration_sha256 == identity =>
            {
                Some(trial_number)
            }
            _ => None,
        }) {
            return Ok((number, None));
        }
        let trial_number = trial_count(&entries)?
            .checked_add(1)
            .ok_or(Error::InvalidIdentity)?;
        let trial = serde_json::to_value(Entry {
            declaration_sha256: identity.into(),
            event: Event::DashboardStarted {
                strategy_id: strategy_id.into(),
                trial_number,
            },
        })?;
        let run = json!({
            "kind": KIND,
            "identity": identity,
            "strategy_id": strategy_id,
            "trial_number": trial_number,
            "provenance": provenance,
            "live_eligible": false,
        });
        Ok((
            trial_number,
            Some(TrialAppend {
                ledger: trial,
                run: Some(run),
            }),
        ))
    })
}

pub fn finish(
    registry: &mut Registry,
    identity: &str,
    strategy_id: &str,
    at_ms: i64,
    outcome: Value,
) -> Result<(), Error> {
    registry.append_trial_run(at_ms, |records| {
        let entries = all_entries(&records)?;
        if entries.iter().any(|entry| {
            entry.declaration_sha256 == identity
                && matches!(entry.event, Event::DashboardFinished { .. })
        }) {
            return Ok(((), None));
        }
        let terminal = serde_json::to_value(Entry {
            declaration_sha256: identity.into(),
            event: Event::DashboardFinished {
                strategy_id: strategy_id.into(),
                outcome,
            },
        })?;
        Ok((
            (),
            Some(TrialAppend {
                ledger: terminal,
                run: None,
            }),
        ))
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
