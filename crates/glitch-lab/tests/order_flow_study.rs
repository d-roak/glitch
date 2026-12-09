#![allow(clippy::unwrap_used, clippy::float_arithmetic)]

use glitch_lab::{
    evidence::{EvidenceError, TrialLedger, TrialOutcome},
    study::{StudyDeclaration, StudyError},
};

const STUDY: &str = r#"
id = "btc-delayed-order-flow"
declared_trials = 6
splitter = "purged_walk_forward"
cost_cases = ["no_execution_probability_diagnostic"]
delays = []
controls = ["executable", "no_signal", "queue_probe"]
layers = {}

[thresholds]
prior = "no_edge"

[validation]
groups = 4
test_groups = 1
initial_train_groups = 2
embargo_ms = 600000
max_label_horizon_ms = 300000

[grid]
feature = ["bbo_ofi", "trade_flow", "integrated_ofi"]
direction = ["continuation", "reversal"]

[order_flow]
market = "BTC"
window_ms = 10000
horizon_ms = 300000
delay_ms = 1250
measured_latency_ms = 250
max_quote_gap_ms = 2000
max_source_age_ms = 1000
max_clock_divergence_ms = 100
haircut_bps = 2500
"#;

#[test]
fn freezes_shared_settings_and_resolves_only_declared_cells() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let plan = study.order_flow().unwrap();
    assert_eq!(plan.market(), "BTC");
    assert_eq!(plan.horizon_ms(), 300_000);
    assert_eq!(study.cells().len(), 6);
    let restored = StudyDeclaration::from_json(study.canonical_json().as_bytes()).unwrap();
    assert_eq!(restored.sha256(), study.sha256());
    let changed = StudyDeclaration::from_toml(&STUDY.replace("1250", "1251")).unwrap();
    assert_ne!(changed.sha256(), study.sha256());
    for cell in study.cells() {
        let (_, variant) = study.order_flow_variant(cell).unwrap();
        assert_eq!(
            variant.forecast(0.5, 1.0).unwrap() > 0.5,
            cell["direction"] == "continuation"
        );
        assert_eq!(variant.haircut.to_bits(), 0.25_f64.to_bits());
    }
    let subset = StudyDeclaration::from_toml(
        &STUDY
            .replace("declared_trials = 6", "declared_trials = 3")
            .replace(", \"reversal\"", ""),
    )
    .unwrap();
    for cell in study
        .cells()
        .iter()
        .filter(|cell| cell["direction"] == "reversal")
    {
        assert!(subset.order_flow_variant(cell).is_none());
    }
}

#[test]
fn rejects_unsafe_or_undeclared_settings() {
    for (before, after) in [
        ("1250", "1249"),
        ("1250", "999"),
        (
            "measured_latency_ms = 250",
            "measured_latency_ms = 18446744073709551615",
        ),
        ("horizon_ms = 300000\ndelay", "horizon_ms = 300001\ndelay"),
        ("haircut_bps = 2500", "haircut_bps = 0"),
        ("haircut_bps = 2500", "haircut_bps = 10001"),
        ("window_ms = 10000", "window_ms = 0"),
        ("max_quote_gap_ms = 2000", "max_quote_gap_ms = 0"),
        ("max_source_age_ms = 1000", "max_source_age_ms = 0"),
        ("market = \"BTC\"", "market = \" BTC\""),
        ("bbo_ofi", "future_signal"),
        ("reversal", "unknown_direction"),
        ("feature = [", "other = ["),
        ("embargo_ms = 600000", "embargo_ms = 300000"),
        ("purged_walk_forward", "cpcv"),
        ("\"queue_probe\"", "\"wrong_control\""),
    ] {
        assert!(
            matches!(
                StudyDeclaration::from_toml(&STUDY.replace(before, after)),
                Err(StudyError::OrderFlow)
            ),
            "{before} -> {after}"
        );
    }
    assert!(StudyDeclaration::from_toml(&format!("{STUDY}\nundeclared = 1")).is_err());
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let json = study
        .canonical_json()
        .replace("\"haircut_bps\":", "\"undeclared\":");
    assert!(StudyDeclaration::from_json(json.as_bytes()).is_err());
}

#[test]
fn ledger_keeps_negative_outcomes_and_requires_every_cell() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lab.sqlite3");
    let artifacts = glitch_store::ArtifactStore::new(dir.path());
    let mut ledger = TrialLedger::open(&db, &artifacts, &study).unwrap();
    assert!(matches!(
        ledger.export_snapshot(1),
        Err(EvidenceError::MissingCells(6))
    ));
    let outcomes = [
        TrialOutcome::Rejected,
        TrialOutcome::Failed,
        TrialOutcome::Unavailable,
        TrialOutcome::Untestable,
        TrialOutcome::Rejected,
        TrialOutcome::Failed,
    ];
    for (cell, outcome) in study.cells().iter().zip(outcomes) {
        ledger.record(cell, outcome, 2).unwrap();
    }
    ledger.export_snapshot(3).unwrap();
    drop(ledger);
    let persisted = TrialLedger::read_only(&db, &study)
        .unwrap()
        .recorded_outcomes()
        .unwrap();
    for (cell, outcome) in study.cells().iter().zip(outcomes) {
        assert_eq!(persisted.get(cell), Some(&outcome));
    }
}

fn with_replay(study: &str, digest: &str, decisions: &str) -> String {
    format!(
        "{study}\n[[order_flow.archives]]\nsummary_sha256 = \"{digest}\"\ndecision_ms = {decisions}\n"
    )
}

#[test]
fn rejects_invalid_frozen_archive_schedules() {
    let digest = "a".repeat(64);
    for decisions in ["[]", "[11249]", "[12000, 12000]", "[15000, 12000]"] {
        assert!(StudyDeclaration::from_toml(&with_replay(STUDY, &digest, decisions)).is_err());
    }
    assert!(StudyDeclaration::from_toml(&with_replay(STUDY, "bad", "[12000]")).is_err());
    let first = with_replay(STUDY, &digest, "[12500]");
    assert!(StudyDeclaration::from_toml(&with_replay(&first, &digest, "[15000]")).is_err());
    assert!(StudyDeclaration::from_toml(&with_replay(&first, &"b".repeat(64), "[12500]")).is_err());
    assert!(StudyDeclaration::from_toml(&format!("{first}unexpected = true")).is_err());
    let oversized = format!("{:?}", (12000..12033).collect::<Vec<_>>());
    assert!(StudyDeclaration::from_toml(&with_replay(STUDY, &digest, &oversized)).is_err());
    let both = with_replay(&first, &"b".repeat(64), "[12501]");
    assert_eq!(
        StudyDeclaration::from_toml(&both)
            .unwrap()
            .order_flow()
            .unwrap()
            .archive_digests()
            .collect::<Vec<_>>(),
        [digest.clone(), "b".repeat(64)]
    );
    let first = StudyDeclaration::from_toml(&first).unwrap();
    let second = StudyDeclaration::from_toml(&with_replay(STUDY, &digest, "[12501]")).unwrap();
    assert_ne!(first.sha256(), second.sha256());
}

#[test]
fn archive_replay_uses_the_frozen_delay_and_preserves_unavailable_decisions() {
    use flate2::{Compression, write::GzEncoder};
    use glitch_lab::study::{OrderFlowReplayError, replay_order_flow_archive};
    use serde_json::json;
    use std::{fs, io::Write, path::Path};

    let dir = tempfile::tempdir().unwrap();
    let source = b"# synthetic fixture\n";
    fs::create_dir(dir.path().join("source")).unwrap();
    fs::write(dir.path().join("source/ticks.py"), source).unwrap();
    let archive_declaration = serde_json::to_vec(&serde_json::json!({
        "schema_version": 1,
        "classification": "public_tick_capture_not_strategy_validation",
        "declared_at_ms": 1000,
        "live_eligible": false,
        "coins": ["BTC"],
        "channels": ["bbo", "l2Book", "trades"],
        "requested_seconds": 30,
        "max_raw_bytes": 1_048_576,
        "max_records": 100,
        "code_sha256": {"ticks.py": glitch_canon::sha256_hex(source)}
    }))
    .unwrap();
    fs::write(dir.path().join("declaration.json"), &archive_declaration).unwrap();
    let book = |time, size| {
        json!({"channel":"bbo", "data":{
            "coin":"BTC", "time":time, "bbo":[{"px":"100","sz":size,"n":1},
                                            {"px":"101","sz":"2","n":1}]
        }})
    };
    let fast_book = |time, size| {
        json!({"channel":"l2Book","data":{
            "coin":"BTC","time":time,"fast":true,"levels":[
                (96..=100).rev().map(|px| json!({"px":px.to_string(),"sz":size,"n":1})).collect::<Vec<_>>(),
                (101..=105).map(|px| json!({"px":px.to_string(),"sz":"2","n":1})).collect::<Vec<_>>()
            ]
        }})
    };
    let records = [
        (1000_u64, "connected", json!({})),
        (
            1000,
            "message",
            json!({"channel":"subscriptionResponse","data":{
                "method":"subscribe","subscription":{"type":"trades","coin":"BTC"}
            }}),
        ),
        (1000, "message", book(1000, "2")),
        (1000, "message", fast_book(1000, "2")),
        (1900, "message", book(1900, "4")),
        (1900, "message", fast_book(1900, "4")),
        (2001, "message", book(2001, "100")),
    ]
    .map(|(received_ms, kind, payload)| {
        json!({
            "kind":kind, "received_ms":received_ms,
            "monotonic_ns":received_ms * 1_000_000, "connection":1, "payload":payload
        })
        .to_string()
            + "\n"
    })
    .concat();
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(records.as_bytes()).unwrap();
    let gzip = gzip.finish().unwrap();
    fs::write(dir.path().join("events-0000.jsonl.gz"), &gzip).unwrap();
    let summary = serde_json::to_vec(&json!({
        "declaration_sha256": glitch_canon::sha256_hex(&archive_declaration),
        "ended_at_ms": 15000,
        "live_eligible": false,
        "complete": false,
        "continuous_connection": false,
        "records": 7,
        "raw_bytes": records.len(),
        "trade_events": 0,
        "files": {"events-0000.jsonl.gz": {"bytes": gzip.len(), "sha256": glitch_canon::sha256_hex(&gzip)}}
    })).unwrap();
    fs::write(dir.path().join("summary.json"), &summary).unwrap();
    let digest = glitch_canon::sha256_hex(&summary);
    let settings = STUDY
        .replace("window_ms = 10000", "window_ms = 1000")
        .replace("max_source_age_ms = 1000", "max_source_age_ms = 100");
    let frozen =
        StudyDeclaration::from_toml(&with_replay(&settings, &digest, "[3250, 3750]")).unwrap();
    let replay = replay_order_flow_archive(&frozen, &digest, dir.path()).unwrap();
    assert_eq!(replay.study_sha256, frozen.sha256());
    assert_eq!(replay.archive.summary_sha256, digest);
    assert!(!replay.archive.complete);
    assert_eq!(
        replay
            .rows
            .iter()
            .map(|row| row.decision_ms)
            .collect::<Vec<_>>(),
        [3250, 3750]
    );
    let mut rows = replay.rows.iter();
    let first = rows.next().unwrap();
    let covered = first.bbo.as_ref().unwrap();
    assert!(covered.book.approximate);
    assert_eq!(
        covered
            .book
            .normalized_numerators
            .each_ref()
            .map(ToString::to_string),
        ["4"]
    );
    let depth = first.fast_book.as_ref().unwrap();
    assert!(depth.book.approximate);
    assert_eq!(
        depth
            .book
            .normalized_numerators
            .each_ref()
            .map(ToString::to_string),
        ["20"; 5]
    );
    assert!(replay.fast_book_requested);
    let stale = rows.next().unwrap();
    assert!(stale.bbo.is_none());
    assert!(stale.fast_book.is_none());
    assert!(matches!(
        replay_order_flow_archive(&frozen, &"b".repeat(64), Path::new("does-not-exist")),
        Err(OrderFlowReplayError::UndeclaredArchive)
    ));

    // Whitespace makes a different summary with identical decoded metadata.
    let mut changed_summary = summary;
    changed_summary.push(b' ');
    fs::write(dir.path().join("summary.json"), changed_summary).unwrap();
    assert!(matches!(
        replay_order_flow_archive(&frozen, &digest, dir.path()),
        Err(OrderFlowReplayError::ArchiveDigestMismatch { .. })
    ));
}
