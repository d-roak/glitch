#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use glitch_lab::imbalance_study::run;
use serde_json::{Value, json};

fn declaration() -> Value {
    let mut variants = Vec::new();
    for horizon in [30_000, 60_000] {
        variants.push(json!({
            "sampling": {
                "coin": "BTC", "channel": "bbo", "trigger_ms": [0],
                "delay_ms": 1000, "horizon_ms": horizon,
                "max_age_ms": 1000, "max_gap_ms": 1000, "max_clock_skew_ms": 100
            },
            "logistic": {"imbalance_edges": [], "spread_edges": []},
            "permutation": {
                "first_bar_ms": 600000, "bar_ms": 1000, "label_horizon_ms": horizon,
                "rows_per_block": 120, "mode": "within_utc_day",
                "matching": {"kind": "unrestricted"}, "trial_id": "fixture", "alpha_ppm": 50000,
                "score_unit": "brier_gain_ppb", "draws": 1000, "seed": 1
            }
        }));
    }
    json!({
        "version": 1, "archive_declaration_sha256": "a".repeat(64),
        "archive_summary_sha256": "b".repeat(64), "variants": variants
    })
}

#[test]
fn rejects_unknown_fields_and_duplicate_variants_before_creating_a_ledger() {
    let dir = tempfile::tempdir().unwrap();
    let registry = dir.path().join("registry.sqlite3");
    let artifacts = dir.path().join("artifacts");
    let archive = dir.path().join("archive");
    let mut unknown = declaration();
    unknown["variants"][0]["sampling"]["unused"] = json!(1);
    let mut duplicate = declaration();
    duplicate["variants"][1] = duplicate["variants"][0].clone();
    for input in [unknown, duplicate] {
        assert!(
            run(
                &serde_json::to_vec(&input).unwrap(),
                &archive,
                &registry,
                &artifacts,
                &"c".repeat(64),
                100
            )
            .is_err()
        );
        assert!(!registry.exists());
        assert!(!artifacts.exists());
    }
}

#[test]
fn records_every_failed_variant_with_an_artifact_and_resumes_without_replacing_it() {
    let dir = tempfile::tempdir().unwrap();
    let registry = dir.path().join("registry.sqlite3");
    let artifacts = dir.path().join("artifacts");
    let archive = dir.path().join("archive");
    let input = serde_json::to_vec(&declaration()).unwrap();
    let evaluate = |at_ms| {
        let result = run(
            &input,
            &archive,
            &registry,
            &artifacts,
            &"c".repeat(64),
            at_ms,
        )
        .unwrap();
        serde_json::from_str::<Value>(&result).unwrap()
    };
    let report = evaluate(100);
    assert_eq!(report["complete"], true);
    assert_eq!(report["raw_n"], 2);
    for row in report["rows"].as_array().unwrap() {
        assert_eq!(row["outcome"], "failed");
        let digest = row["artifact_sha256"].as_str().unwrap();
        let store = glitch_store::ArtifactStore::new(&artifacts);
        let evidence: Value = serde_json::from_slice(&store.get(digest).unwrap()).unwrap();
        assert_eq!(evidence["status"], "failed");
        assert!(evidence["reason"].is_string());
    }
    assert_eq!(evaluate(200), report);
}

#[test]
fn retains_coverage_for_verified_archives_and_rejects_mismatched_hashes() {
    use std::{fs, io::Write};

    use glitch_canon::sha256_hex;

    let dir = tempfile::tempdir().unwrap();
    let registry = dir.path().join("registry.sqlite3");
    let artifacts = dir.path().join("artifacts");
    let archive = dir.path().join("archive");
    fs::create_dir_all(archive.join("source")).unwrap();
    let source = b"# fixture collector\n";
    fs::write(archive.join("source/ticks.py"), source).unwrap();
    let metadata = serde_json::to_vec(&json!({
        "schema_version": 1, "classification": "public_tick_capture_not_strategy_validation",
        "declared_at_ms": 1000, "live_eligible": false, "coins": ["BTC"],
        "channels": ["bbo", "l2Book", "trades"], "requested_seconds": 5, "max_raw_bytes": 10000,
        "max_records": 10, "code_sha256": {"ticks.py": sha256_hex(source)}
    }))
    .unwrap();
    let records = br#"{"kind":"message","received_ms":1000,"monotonic_ns":10,"connection":1,"payload":{"channel":"pong"}}
"#;
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(records).unwrap();
    let gzip = gzip.finish().unwrap();
    fs::write(archive.join("events-0000.jsonl.gz"), &gzip).unwrap();
    let metadata_sha = sha256_hex(&metadata);
    fs::write(archive.join("declaration.json"), metadata).unwrap();
    let summary = serde_json::to_vec(&json!({
        "declaration_sha256": metadata_sha, "ended_at_ms": 5000, "live_eligible": false,
        "complete": false, "continuous_connection": false, "records": 1,
        "raw_bytes": records.len(), "trade_events": 0,
        "files": {"events-0000.jsonl.gz": {"sha256": sha256_hex(&gzip), "bytes": gzip.len()}}
    }))
    .unwrap();
    let summary_sha = sha256_hex(&summary);
    fs::write(archive.join("summary.json"), summary).unwrap();

    let mut input = declaration();
    input["archive_declaration_sha256"] = json!(metadata_sha);
    let evaluate = |input: &Value, outcome: &str| {
        let snapshot = run(
            &serde_json::to_vec(input).unwrap(),
            &archive,
            &registry,
            &artifacts,
            &"c".repeat(64),
            100,
        )
        .unwrap();
        let snapshot: Value = serde_json::from_str(&snapshot).unwrap();
        assert_eq!(snapshot["complete"], true);
        let store = glitch_store::ArtifactStore::new(&artifacts);
        snapshot["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let evidence = serde_json::from_slice::<Value>(
                    &store.get(row["artifact_sha256"].as_str().unwrap()).unwrap(),
                )
                .unwrap();
                assert_eq!(row["outcome"], outcome, "{evidence}");
                evidence
            })
            .collect::<Vec<_>>()
    };
    for evidence in evaluate(&input, "failed") {
        assert_eq!(
            evidence["reason"],
            "summary.json: capture hash differs from the study declaration"
        );
    }
    input["archive_summary_sha256"] = json!(summary_sha);
    for evidence in evaluate(&input, "unavailable") {
        assert_eq!(evidence["status"], "evaluated");
        assert_eq!(
            evidence["report"]["evaluation"]["unavailable_triggers"],
            json!([0])
        );
        assert_eq!(evidence["report"]["permutation"]["expected_rows"], 600);
        assert_eq!(evidence["report"]["permutation"]["matched_rows"], 0);
    }
}
