#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::{fs, io::Write, path::Path};

use flate2::{Compression, write::GzEncoder};
use glitch_canon::sha256_hex;
use glitch_collect::ticks::{
    order_flow::{FlowRequest, replay_order_flow, replay_order_flow_batch},
    verify_archive,
};
use serde_json::{Value, json};

const PONG: &str = r#"{"kind":"message","received_ms":1000,"monotonic_ns":10,"connection":1,"payload":{"channel":"pong"}}"#;

fn write_archive(root: &Path, records: &str, count: u64) {
    write_archive_spanning(root, records, count, 5, 5000);
}

fn write_archive_spanning(root: &Path, records: &str, count: u64, seconds: u64, ended_ms: u64) {
    fs::create_dir(root.join("source")).unwrap();
    let source = b"# frozen collector\n";
    fs::write(root.join("source/ticks.py"), source).unwrap();
    let declaration = json!({
        "schema_version": 1,
        "classification": "public_tick_capture_not_strategy_validation",
        "declared_at_ms": 1000,
        "live_eligible": false,
        "coins": ["BTC", "ETH"],
        "channels": ["bbo", "l2Book", "trades"],
        "requested_seconds": seconds,
        "max_raw_bytes": 1_048_576,
        "max_records": 100,
        "code_sha256": {"ticks.py": sha256_hex(source)}
    });
    let declaration = serde_json::to_vec(&declaration).unwrap();
    fs::write(root.join("declaration.json"), &declaration).unwrap();
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(records.as_bytes()).unwrap();
    let gzip = gzip.finish().unwrap();
    fs::write(root.join("events-0000.jsonl.gz"), &gzip).unwrap();
    let summary = json!({
        "declaration_sha256": sha256_hex(&declaration),
        "ended_at_ms": ended_ms,
        "live_eligible": false,
        "complete": false,
        "continuous_connection": false,
        "records": count,
        "raw_bytes": records.len(),
        "trade_events": records.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).filter(|row| row["payload"]["channel"] == "trades").map(|row| row["payload"]["data"].as_array().unwrap().len()).sum::<usize>(),
        "files": {"events-0000.jsonl.gz": {"sha256": sha256_hex(&gzip), "bytes": gzip.len()}}
    });
    fs::write(
        root.join("summary.json"),
        serde_json::to_vec(&summary).unwrap(),
    )
    .unwrap();
}

#[test]
fn accepts_finalized_failed_capture() {
    let dir = tempfile::tempdir().unwrap();
    let records = format!(
        "{PONG}\n{}\n",
        json!({"kind":"disconnect","received_ms":1001,"monotonic_ns":11,"connection":1,
               "payload":{"reason":"timeout"}})
    );
    write_archive(dir.path(), &records, 2);
    let result = verify_archive(dir.path()).unwrap();
    assert_eq!(result.records, 2);
    assert!(!result.complete);
    assert!(!result.continuous_connection);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
}

#[test]
fn rejects_tampering_with_declared_source_or_chunks() {
    for name in [
        "source/ticks.py",
        "events-0000.jsonl.gz",
        "declaration.json",
    ] {
        let dir = tempfile::tempdir().unwrap();
        write_archive(dir.path(), &format!("{PONG}\n"), 1);
        fs::write(dir.path().join(name), b"changed").unwrap();
        assert!(verify_archive(dir.path()).is_err(), "{name}");
    }
}

#[test]
fn rejects_invalid_records_even_with_valid_chunk_hashes() {
    let mut trade: Value = serde_json::from_str(PONG).unwrap();
    trade["payload"] = json!({"channel":"trades","data":[{"coin":"BTC","time":1000,"tid":1,
        "hash":"public","side":"B","px":"10","sz":"1","users":["one","two"]}]});
    for records in [
        PONG.to_owned(),
        format!(
            "{PONG}\n{}\n",
            PONG.replace("\"monotonic_ns\":10", "\"monotonic_ns\":9")
        ),
        format!(
            "{}\n",
            PONG.replace("\"connection\":1", "\"connection\":1,\"connection\":1")
        ),
        format!("{trade}\n"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        write_archive(dir.path(), &records, records.lines().count() as u64);
        assert!(verify_archive(dir.path()).is_err(), "{records}");
    }
}

#[test]
fn rejects_summary_total_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &format!("{PONG}\n"), 2);
    assert!(verify_archive(dir.path()).is_err());
}

#[test]
fn rejects_truncated_gzip_with_matching_manifest() {
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &format!("{PONG}\n"), 1);
    let path = dir.path().join("events-0000.jsonl.gz");
    let mut gzip = fs::read(&path).unwrap();
    gzip.truncate(gzip.len() - 3);
    fs::write(&path, &gzip).unwrap();
    let path = dir.path().join("summary.json");
    let mut summary: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    summary["files"]["events-0000.jsonl.gz"] =
        json!({"sha256": sha256_hex(&gzip), "bytes": gzip.len()});
    fs::write(&path, serde_json::to_vec(&summary).unwrap()).unwrap();
    assert!(verify_archive(dir.path()).is_err());
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_source_even_if_the_hash_matches() {
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &format!("{PONG}\n"), 1);
    let archive_source = dir.path().join("source/ticks.py");
    let original = dir.path().join("original.py");
    fs::rename(&archive_source, &original).unwrap();
    std::os::unix::fs::symlink(original, archive_source).unwrap();
    assert!(verify_archive(dir.path()).is_err());
}

fn flow_archive(root: &Path, break_coverage: Option<&str>) {
    let trade = json!({"coin":"BTC","time":1490,"tid":7,"hash":"public",
                       "side":"B","px":"100","sz":"3"});
    let quote = |coin: &str, time, size| {
        json!({"channel":"bbo","data":{
        "coin":coin,"time":time,"bbo":[{"px":"100","sz":size,"n":1},
                                      {"px":"101","sz":"2","n":1}]}})
    };
    let depth = |time, size, fast| {
        json!({"channel":"l2Book","data":{
        "coin":"BTC","time":time,"fast":fast,"levels":[
            (96..=100).rev().map(|px| json!({"px":px.to_string(),"sz":size,"n":1})).collect::<Vec<_>>(),
            (101..=105).map(|px| json!({"px":px.to_string(),"sz":"2","n":1})).collect::<Vec<_>>()
        ]}})
    };
    let records = [
        (1000, "connected", json!({})),
        (1000, "message", json!({"channel":"subscriptionResponse","data":{
            "method":"subscribe","subscription":{"type":"trades","coin":"BTC"}}})),
        (1000, "message", quote("BTC", 1000, "2")),
        (1000, "message", depth(1000, "2", true)),
        (1200, "message", quote("ETH", 1200, "80")),
        (1500, "message", json!({"channel":"trades","data":[trade.clone(),trade]})),
        (1600, if break_coverage == Some("disconnect") {"disconnect"} else {"message"},
            if break_coverage == Some("disconnect") {json!({"reason":"gap"})}
            else {json!({"channel":"pong"})}),
        (1900, "message", quote("BTC", if break_coverage == Some("stale") {1000} else {1900}, "4")),
        (1900, "message", depth(1900, "4", break_coverage != Some("slow"))),
        (2001, "message", quote("BTC", 2001, "100")),
    ].map(|(received_ms, kind, payload)| json!({
        "kind":kind,"received_ms":received_ms,
        "monotonic_ns":if break_coverage == Some("clock") {received_ms * 1000} else {received_ms * 1_000_000},
        "connection":1,"payload":payload
    }).to_string() + "\n").concat();
    write_archive(root, &records, 10);
}

fn flow_request() -> FlowRequest<'static> {
    FlowRequest {
        coin: "BTC",
        decision_ms: 3000,
        width_ms: 1000,
        delay_ms: 1000,
        measured_latency_ms: 0,
        max_quote_gap_ms: 1000,
        max_source_age_ms: 250,
        max_clock_divergence_ms: 10,
    }
}

#[test]
fn archive_flow_is_delayed_isolated_and_deduplicated() {
    let dir = tempfile::tempdir().unwrap();
    flow_archive(dir.path(), None);
    let request = flow_request();
    let report = replay_order_flow::<1>(dir.path(), request).unwrap();
    let features = report.features.unwrap();
    assert!(features.book.approximate);
    assert_eq!(features.book.normalized_numerators[0].to_string(), "4");
    assert_eq!(features.book.depth_denominator.to_string(), "6");
    assert_eq!(features.trades.buy_volume.to_string(), "3");
    assert_eq!(features.duplicate_trades, 1);
    assert!(!report.archive.complete);
    assert!(
        replay_order_flow::<1>(
            dir.path(),
            FlowRequest {
                coin: "SOL",
                ..request
            }
        )
        .is_err()
    );
    assert!(
        replay_order_flow::<1>(
            dir.path(),
            FlowRequest {
                delay_ms: 999,
                ..request
            }
        )
        .is_err()
    );
}

#[test]
fn archive_flow_withholds_features_across_gaps_and_stale_quotes() {
    for case in ["disconnect", "stale", "clock"] {
        let dir = tempfile::tempdir().unwrap();
        flow_archive(dir.path(), Some(case));
        let report = replay_order_flow::<1>(dir.path(), flow_request()).unwrap();
        assert!(report.features.is_none(), "{case}");
    }
}

#[test]
fn archive_flow_requires_fast_five_rank_books_for_depth() {
    for case in [None, Some("slow")] {
        let dir = tempfile::tempdir().unwrap();
        flow_archive(dir.path(), case);
        let report = replay_order_flow::<5>(dir.path(), flow_request()).unwrap();
        if case.is_some() {
            assert!(report.features.is_none());
        } else {
            let features = report.features.unwrap();
            assert!(features.book.approximate);
            assert_eq!(
                features.book.normalized_numerators.map(|n| n.to_string()),
                ["20"; 5]
            );
            assert_eq!(features.book.depth_denominator.to_string(), "30");
        }
    }
}

fn quote(receipt: u64, source: u64, bid: u64, ask: u64) -> Value {
    json!({"kind":"message","received_ms":receipt,"monotonic_ns":receipt*1_000_000,
        "connection":1,"payload":{"channel":"bbo","data":{"coin":"BTC","time":source,
            "bbo":[{"px":bid.to_string(),"sz":"3","n":1},
                   {"px":ask.to_string(),"sz":"1","n":1}]}}})
}

fn sampling(events: &[Value]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let records: String = events.iter().map(|event| format!("{event}\n")).collect();
    write_archive_spanning(dir.path(), &records, events.len() as u64, 60, 40_000);
    dir
}

fn sampling_plan() -> Value {
    json!({"coin":"BTC","channel":"bbo","trigger_ms":[1000, 2000, 3000],
        "delay_ms":1000,"horizon_ms":30000,"max_age_ms":1000,"max_gap_ms":15000,"max_clock_skew_ms":250})
}

#[test]
fn samples_delayed_as_of_quotes_and_retains_unavailable_decisions() {
    use glitch_collect::ticks::sampling::{SamplingPlan, sample_archive};

    let dir = sampling(&[
        quote(1000, 1000, 90, 92),
        quote(2000, 1999, 100, 102),
        quote(2001, 2001, 102, 104),
        quote(10_000, 10_000, 104, 106),
        quote(20_000, 20_000, 105, 107),
        quote(31_999, 31_999, 109, 111),
        quote(32_001, 32_000, 199, 201),
    ]);
    let result = sample_archive(
        dir.path(),
        &serde_json::from_value::<SamplingPlan>(sampling_plan()).unwrap(),
    )
    .unwrap();
    assert_eq!(result.rows.len(), 3);
    let first = result.rows[0].pair.as_ref().unwrap();
    assert_eq!(
        first
            .start()
            .mid()
            .compare(&glitch_num::Dec::parse("101").unwrap()),
        std::cmp::Ordering::Equal
    );
    assert_eq!(
        first
            .change()
            .compare(&glitch_num::Dec::parse("9").unwrap()),
        std::cmp::Ordering::Equal
    );
    assert!(result.rows[1].pair.is_none());
    assert!(result.rows[2].pair.is_none());

    use glitch_collect::ticks::imbalance::{ArchiveReport, LogisticPlan, evaluate_archive};
    let report = evaluate_archive(
        dir.path(),
        &result.plan,
        &LogisticPlan {
            imbalance_edges: vec![],
            spread_edges: vec![],
        },
    )
    .unwrap();
    assert_eq!(report.summary_sha256, result.archive.summary_sha256);
    assert_eq!(report.unavailable_triggers, [2000, 3000]);
    assert!(report.folds[0].scores.is_none());
    let mut serialized = serde_json::to_value(report).unwrap();
    assert!(serde_json::from_value::<ArchiveReport>(serialized.clone()).is_ok());
    serialized["unknown"] = json!(true);
    assert!(serde_json::from_value::<ArchiveReport>(serialized).is_err());

    fs::write(dir.path().join("events-0000.jsonl.gz"), b"changed").unwrap();
    assert!(
        sample_archive(
            dir.path(),
            &serde_json::from_value(sampling_plan()).unwrap()
        )
        .is_err()
    );
}

fn queue_permutation_plan(first_bar_ms: u64) -> glitch_stats::permutation::PermutationPlan {
    use glitch_stats::permutation::{BlockMode, Matching, PermutationPlan};
    PermutationPlan {
        trial_id: "fixture".into(),
        score_unit: "brier_gain_ppb".into(),
        seed: 42,
        draws: 1000,
        alpha_ppm: 50_000,
        first_bar_ms,
        bar_ms: 150_000,
        rows_per_block: 2,
        label_horizon_ms: 30_000,
        mode: BlockMode::Continuous,
        matching: Matching::Unrestricted {},
    }
}

#[test]
#[allow(clippy::float_arithmetic)]
fn guarded_archive_scores_one_frozen_fold_on_the_declared_cadence() {
    use glitch_collect::ticks::imbalance::{
        LogisticPlan, PermutationOutcome, evaluate_archive_with_permutation,
    };
    use glitch_collect::ticks::sampling::SamplingPlan;

    let dir = tempfile::tempdir().unwrap();
    let mut records = String::new();
    let mut trigger_ms = Vec::new();
    for index in 0..12 {
        let start = 150_000 * index + if index == 0 { 2_000 } else { 0 };
        let end = start + 30_000;
        let end_bid = if index % 4 < 2 { 102 } else { 98 };
        records.push_str(&format!(
            "{}\n{}\n",
            quote(start, start, 100, 102),
            quote(end, end, end_bid, end_bid + 2)
        ));
        trigger_ms.push(start - 1000);
    }
    write_archive_spanning(dir.path(), &records, 24, 1800, 1_800_000);
    let report = evaluate_archive_with_permutation(
        dir.path(),
        &SamplingPlan {
            coin: "BTC".into(),
            channel: "bbo".into(),
            trigger_ms,
            delay_ms: 1000,
            horizon_ms: 30_000,
            max_age_ms: 1000,
            max_gap_ms: 150_000,
            max_clock_skew_ms: 0,
        },
        &LogisticPlan {
            imbalance_edges: vec![],
            spread_edges: vec![],
        },
        &queue_permutation_plan(1_200_000),
    )
    .unwrap();
    let scores = report.evaluation.folds[2].scores.as_ref().unwrap();
    assert_eq!(scores.rows, 4);
    let PermutationOutcome::Scored { report } = report.permutation else {
        unreachable!("complete fold should have scored");
    };
    assert_eq!(report.rows, scores.rows);
    assert_eq!(
        report.observed_gain,
        ((scores.no_signal_brier - scores.logistic_brier) * 1_000_000_000.0).round_ties_even()
            as i64
    );
    assert_eq!(report.p_denominator, 1001);
}

#[test]
fn guarded_archive_retains_an_unavailable_permutation_and_rejects_unknown_fields() {
    use glitch_collect::ticks::imbalance::{
        GuardedArchiveReport, LogisticPlan, PermutationOutcome, evaluate_archive_with_permutation,
    };
    let dir = sampling(&[
        quote(1000, 1000, 90, 92),
        quote(2000, 2000, 100, 102),
        quote(12_000, 12_000, 104, 106),
        quote(22_000, 22_000, 105, 107),
        quote(32_000, 32_000, 109, 111),
    ]);
    let plan = queue_permutation_plan(0);
    let report = evaluate_archive_with_permutation(
        dir.path(),
        &serde_json::from_value(sampling_plan()).unwrap(),
        &LogisticPlan {
            imbalance_edges: vec![],
            spread_edges: vec![],
        },
        &plan,
    )
    .unwrap();
    assert_eq!(report.evaluation.folds[0].pairs, 1);
    assert!(matches!(
        &report.permutation,
        PermutationOutcome::Unavailable {
            expected_rows: 4,
            matched_rows: 0,
            plan: actual,
        } if actual == &plan
    ));
    let mut encoded = serde_json::to_value(report).unwrap();
    assert!(serde_json::from_value::<GuardedArchiveReport>(encoded.clone()).is_ok());
    encoded["permutation"]["unknown"] = json!(true);
    assert!(serde_json::from_value::<GuardedArchiveReport>(encoded).is_err());
}

#[test]
fn rejects_labels_across_disconnect_or_invalid_book_or_clock_gap() {
    use glitch_collect::ticks::sampling::sample_archive;

    let mut suspended = quote(11_000, 11_000, 105, 107);
    suspended["monotonic_ns"] = json!(10_000_000_000_u64);
    for break_event in [
        json!({"kind":"disconnect","received_ms":11_000,"monotonic_ns":11_000_000_000_u64,
               "connection":1,"payload":{"reason":"timeout"}}),
        quote(11_000, 11_000, 106, 105),
        quote(11_000, 9_000, 105, 107),
        suspended,
    ] {
        let dir = sampling(&[
            quote(2000, 2000, 100, 102),
            quote(10_000, 10_000, 104, 106),
            break_event,
            quote(20_000, 20_000, 105, 107),
            quote(32_000, 32_000, 109, 111),
        ]);
        let result = sample_archive(
            dir.path(),
            &serde_json::from_value(sampling_plan()).unwrap(),
        )
        .unwrap();
        assert!(result.rows[0].pair.is_none());
    }
}

#[test]
fn rejects_unknown_sampling_fields() {
    let mut plan = sampling_plan();
    plan["other"] = json!(1);
    assert!(serde_json::from_value::<glitch_collect::ticks::sampling::SamplingPlan>(plan).is_err());
}

#[test]
fn rejects_stale_endpoints_and_waits_for_confirmed_coverage() {
    use glitch_collect::ticks::sampling::sample_archive;

    for last_quote in [31_999, 32_001] {
        let dir = sampling(&[
            quote(2000, 2000, 100, 102),
            quote(12_000, 12_000, 104, 106),
            quote(22_000, 22_000, 105, 107),
            quote(last_quote, last_quote, 109, 111),
        ]);
        let result = sample_archive(
            dir.path(),
            &serde_json::from_value(sampling_plan()).unwrap(),
        )
        .unwrap();
        assert!(result.rows[0].pair.is_none());
    }
}

#[test]
fn archive_control_event_invalidates_quotes_at_the_same_millisecond() {
    use glitch_collect::ticks::sampling::sample_archive;

    let dir = sampling(&[
        quote(2000, 2000, 100, 102),
        quote(12_000, 12_000, 104, 106),
        quote(22_000, 22_000, 105, 107),
        quote(32_000, 32_000, 109, 111),
        json!({"kind":"disconnect","received_ms":32_000,"monotonic_ns":32_000_000_001_u64,
               "connection":1,"payload":{"reason":"timeout"}}),
    ]);
    let result = sample_archive(
        dir.path(),
        &serde_json::from_value(sampling_plan()).unwrap(),
    )
    .unwrap();
    assert!(result.rows[0].pair.is_none());
}

fn paired_archive(root: &Path, fault: &str, late_price: &str) {
    let quote = |coin, time, price| {
        json!({"channel":"bbo","data":{
            "coin":coin,"time":time,"bbo":[{"px":price,"sz":"1","n":1},
                                          {"px":"110","sz":"2","n":1}]}
        })
    };
    let records = [
        (1000, "connected", json!({})),
        (1010, "message", quote("BTC", 1005, "100")),
        (1020, "message", quote("ETH", 1015, "101")),
        (
            1500,
            if fault == "disconnect" {
                "disconnect"
            } else {
                "message"
            },
            if fault == "disconnect" {
                json!({"reason":"gap"})
            } else {
                json!({"channel":"pong"})
            },
        ),
        (
            1810,
            "message",
            quote(
                "BTC",
                if fault == "source" { 1004 } else { 1805 },
                "102.125",
            ),
        ),
        (1820, "message", quote("ETH", 1815, "103")),
        (2001, "message", quote("BTC", 2000, late_price)),
    ]
    .map(|(received_ms, kind, payload)| {
        json!({
            "kind":kind,"received_ms":received_ms,
            "monotonic_ns":received_ms * if fault == "clock" { 1000 } else { 1_000_000 },
            "connection":1,"payload":payload
        })
        .to_string()
            + "\n"
    })
    .concat();
    write_archive(root, &records, 7);
}

fn pair_request() -> glitch_collect::ticks::lead_lag::PairRequest {
    serde_json::from_value(json!({
        "follower":"ETH","start_ms":1000,"end_ms":2000,
        "max_quote_gap_ms":900,"max_source_age_ms":250,"max_clock_divergence_ms":10
    }))
    .unwrap()
}

#[test]
fn paired_bbo_preserves_async_clocks_and_exact_midpoints() {
    use glitch_collect::ticks::lead_lag::read_pair;
    for late_price in ["104", "109"] {
        let dir = tempfile::tempdir().unwrap();
        paired_archive(dir.path(), "", late_price);
        let batch = read_pair(dir.path(), pair_request()).unwrap();
        let exported = serde_json::to_value(&batch).unwrap();
        let batch: glitch_data::lead_lag::PairReplay = serde_json::from_value(exported).unwrap();
        let quotes = batch.quotes.unwrap();
        assert_eq!(quotes.btc.len(), 2);
        assert_eq!(quotes.follower.len(), 2);
        assert_eq!(quotes.btc[1].receipt_ms, 1810);
        assert_eq!(quotes.btc[1].source_ms, 1805);
        assert_eq!(quotes.btc[1].midpoint, "106.0625");
        let bbo = quotes.btc[1].bbo.as_ref().unwrap();
        assert_eq!(bbo.bid_price, "102.125");
        assert_eq!(bbo.bid_size, "1");
        assert_eq!(bbo.ask_price, "110");
        assert_eq!(bbo.ask_size, "2");
        assert_eq!(quotes.follower[1].receipt_ms, 1820);
        assert_eq!(quotes.max_receipt_age_ms, 5);
    }
}

#[test]
fn paired_bbo_rejects_bad_requests_and_withholds_discontinuous_windows() {
    use glitch_collect::ticks::lead_lag::{Follower, PairRequest, read_pair};
    let dir = tempfile::tempdir().unwrap();
    paired_archive(dir.path(), "disconnect", "104");
    let request = pair_request();
    let mut invalid = serde_json::to_value(request).unwrap();
    invalid["unexpected"] = json!(1);
    assert!(serde_json::from_value::<PairRequest>(invalid).is_err());
    assert!(
        read_pair(
            dir.path(),
            PairRequest {
                start_ms: 2000,
                ..request
            }
        )
        .is_err()
    );
    assert!(
        read_pair(
            dir.path(),
            PairRequest {
                end_ms: 5001,
                ..request
            }
        )
        .is_err()
    );
    assert!(
        read_pair(
            dir.path(),
            PairRequest {
                follower: Follower::Sol,
                ..request
            }
        )
        .is_err()
    );
    assert!(read_pair(dir.path(), request).unwrap().quotes.is_none());
}

#[test]
fn paired_bbo_checks_clock_and_quote_coverage_on_both_streams() {
    use glitch_collect::ticks::lead_lag::read_pair;
    for fault in ["clock", "source"] {
        let dir = tempfile::tempdir().unwrap();
        paired_archive(dir.path(), fault, "104");
        assert!(
            read_pair(dir.path(), pair_request())
                .unwrap()
                .quotes
                .is_none(),
            "{fault}"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    paired_archive(dir.path(), "", "104");
    let request = pair_request();
    for limits in [
        glitch_collect::ticks::lead_lag::PairRequest {
            max_quote_gap_ms: 799,
            ..request
        },
        glitch_collect::ticks::lead_lag::PairRequest {
            max_source_age_ms: 194,
            ..request
        },
    ] {
        assert!(read_pair(dir.path(), limits).unwrap().quotes.is_none());
    }
}

#[test]
fn archive_flow_batch_preserves_cutoff_ties_and_unavailable_rows() {
    let dir = tempfile::tempdir().unwrap();
    flow_archive(dir.path(), None);
    let request = flow_request();
    let requests = [2500, 2900, 3000, 3001].map(|decision_ms| FlowRequest {
        decision_ms,
        width_ms: 900,
        ..request
    });
    let batch = replay_order_flow_batch::<1>(dir.path(), &requests).unwrap();
    assert_eq!(batch.rows.len(), requests.len());
    assert!(batch.rows[0].features.is_none());
    assert_eq!(
        batch.rows[1]
            .features
            .as_ref()
            .unwrap()
            .book
            .normalized_numerators[0]
            .to_string(),
        "4"
    );
    for (row, numerator, depth) in [(&batch.rows[2], "4", "6"), (&batch.rows[3], "392", "108")] {
        let features = row.features.as_ref().unwrap();
        assert_eq!(
            features.book.normalized_numerators[0].to_string(),
            numerator
        );
        assert_eq!(features.book.depth_denominator.to_string(), depth);
        assert_eq!(features.trades.buy_volume.to_string(), "3");
        assert_eq!(features.duplicate_trades, 1);
    }
    for (row, request) in batch.rows.iter().zip(requests) {
        let single = replay_order_flow::<1>(dir.path(), request).unwrap();
        assert_eq!(row.decision_ms, request.decision_ms);
        assert_eq!(row.features, single.features);
        assert_eq!(batch.archive.summary_sha256, single.archive.summary_sha256);
    }
}

#[test]
fn archive_flow_batch_rejects_bad_schedules_and_verifies_past_final_cutoff() {
    let dir = tempfile::tempdir().unwrap();
    flow_archive(dir.path(), None);
    let request = flow_request();
    let invalid = [
        vec![],
        vec![request, request],
        vec![
            request,
            FlowRequest {
                coin: "ETH",
                decision_ms: 3001,
                ..request
            },
        ],
        vec![
            request,
            FlowRequest {
                delay_ms: 999,
                decision_ms: 3001,
                ..request
            },
        ],
        vec![
            request,
            FlowRequest {
                decision_ms: 6001,
                ..request
            },
        ],
    ];
    for requests in invalid {
        assert!(replay_order_flow_batch::<1>(dir.path(), &requests).is_err());
    }

    let invalid_frame = PONG.replace("1000", "4000");
    let records = format!("{invalid_frame}\nnot json\n");
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &records, 2);
    assert!(replay_order_flow_batch::<1>(dir.path(), &[request]).is_err());
}

#[cfg(unix)]
#[test]
fn archive_identity_refuses_linked_metadata() {
    let dir = tempfile::tempdir().unwrap();
    write_archive(dir.path(), &format!("{PONG}\n"), 1);
    let summary = dir.path().join("summary.json");
    let target = dir.path().join("linked-summary.json");
    let declaration_hash = glitch_canon::sha256_file(dir.path().join("declaration.json")).unwrap();
    let summary_hash = glitch_canon::sha256_file(&summary).unwrap();
    glitch_collect::ticks::verify_archive_identity(dir.path(), &declaration_hash, &summary_hash)
        .unwrap();
    fs::rename(&summary, &target).unwrap();
    std::os::unix::fs::symlink(&target, &summary).unwrap();
    let error = glitch_collect::ticks::verify_archive_identity(
        dir.path(),
        &declaration_hash,
        &summary_hash,
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "archive files must be regular files without symlinks"
    );
}
