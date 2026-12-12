#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::BTreeMap,
    panic::{self, AssertUnwindSafe},
};

use glitch_canon::sha256_hex;
use glitch_lab::{
    evidence::dashboard::total_trials,
    guards::{GuardOutcome, run_guard_study},
};
use glitch_store::{Registry, Table};
use serde_json::{Value, json};

#[test]
fn interrupted_attempt_is_counted_and_recorded_before_retry() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("registry.sqlite3");
    let data = b"frozen".to_vec();
    let declaration = serde_json::to_vec(&json!({
        "evaluator_sha256": sha256_hex(b"fixture evaluator"),
        "trials": [{
            "id": "test",
            "input_sha256": sha256_hex(&data),
            "guard": {
                "kind": "blocked_permutation",
                "rows": 8,
                "plan": {
                    "trial_id": "test",
                    "score_unit": "gain",
                    "seed": 1,
                    "draws": 1000,
                    "alpha_ppm": 50_000,
                    "first_bar_ms": 0,
                    "bar_ms": 1,
                    "rows_per_block": 4,
                    "label_horizon_ms": 4,
                    "mode": "continuous",
                    "matching": {"kind": "unrestricted"}
                }
            }
        }]
    }))
    .unwrap();
    let inputs = BTreeMap::from([("test".into(), data)]);
    let interrupted = panic::catch_unwind(AssertUnwindSafe(|| {
        run_guard_study(&path, 1, &declaration, &inputs, |_, _, _| {
            panic!("interrupted scorer");
        })
    }));
    assert!(interrupted.is_err());
    let registry = Registry::open_ro(&path).unwrap();
    assert_eq!(total_trials(&registry).unwrap(), 1);

    let completed = run_guard_study(&path, 2, &declaration, &inputs, |_, _, _| Some(0)).unwrap();
    let result = completed.results.first().unwrap();
    assert_eq!(result.attempt, 2);
    assert!(matches!(result.outcome, GuardOutcome::Rejected { .. }));
    let registry = Registry::open_ro(&path).unwrap();
    assert_eq!(total_trials(&registry).unwrap(), 2);
    let events: Vec<Value> = registry
        .records(Table::LedgerEntries)
        .unwrap()
        .into_iter()
        .map(|record| serde_json::from_str(&record.payload_json).unwrap())
        .collect();
    assert!(
        events
            .iter()
            .map(|event| event
                .pointer("/event/event")
                .and_then(Value::as_str)
                .unwrap())
            .eq([
                "guard_study_declared",
                "guard_attempt_started",
                "guard_attempt_aborted",
                "guard_attempt_started",
                "guard_attempt_finished",
            ])
    );
    registry.verify().unwrap();
}
