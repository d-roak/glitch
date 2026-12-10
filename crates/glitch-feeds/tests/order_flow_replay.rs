#![allow(clippy::unwrap_used)]

use glitch_lab::study::StudyDeclaration;

const STUDY: &str = include_str!("../../glitch-lab/tests/fixtures/order-flow.toml");

#[test]
fn archive_replay_uses_the_frozen_delay_and_preserves_unavailable_decisions() {
    use flate2::{Compression, write::GzEncoder};
    use glitch_feeds::order_flow::{OrderFlowReplayError, replay_order_flow_archive};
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
        (2000, "message", book(2000, "8")),
        (2001, "message", book(2001, "0.5")),
        (2002, "message", book(2002, "7.999")),
        (2500, "message", fast_book(2500, "6")),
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
        "records": 10,
        "raw_bytes": records.len(),
        "trade_events": 0,
        "files": {"events-0000.jsonl.gz": {"bytes": gzip.len(), "sha256": glitch_canon::sha256_hex(&gzip)}}
    })).unwrap();
    fs::write(dir.path().join("summary.json"), &summary).unwrap();
    let digest = glitch_canon::sha256_hex(&summary);
    let settings = STUDY
        .replace("window_ms = 10000", "window_ms = 1000")
        .replace("max_source_age_ms = 1000", "max_source_age_ms = 100");
    let frozen = StudyDeclaration::from_toml(&format!(
        "{settings}\n[[order_flow.archives]]\nsummary_sha256 = \"{digest}\"\ndecision_ms = [3250, 3251, 3252, 3750]\n"
    )).unwrap();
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
        [3250, 3251, 3252, 3750]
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
        ["24"]
    );
    let probe = first.queue_probe.unwrap();
    assert_eq!(probe.received_ms, 2000);
    assert_eq!(probe.call, Some(true));
    assert_eq!(first.forecast_input(None).queue_probe, Some(probe));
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
    let down = rows.next().unwrap().queue_probe.unwrap();
    assert_eq!((down.received_ms, down.call), (2001, Some(false)));
    let abstention = rows.next().unwrap().queue_probe.unwrap();
    assert_eq!((abstention.received_ms, abstention.call), (2002, None));
    let stale = rows.next().unwrap();
    assert!(stale.bbo.is_none());
    assert!(stale.queue_probe.is_none());
    assert!(stale.forecast_input(None).queue_probe.is_none());
    assert!(stale.fast_book.is_some());
    let covered_input = first.feature_input();
    assert_eq!(covered_input.decision_ms, 3250);
    assert_eq!(covered_input.bbo, Some(&covered.book));
    assert_eq!(covered_input.trades, Some(&covered.trades));
    assert_eq!(covered_input.fast_book, Some(&depth.book));
    let stale_input = stale.feature_input();
    assert!(stale_input.bbo.is_none());
    assert!(stale_input.trades.is_none());
    assert!(stale_input.fast_book.is_some());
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
