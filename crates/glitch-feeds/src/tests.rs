use super::*;
use crate::coverage::date;

pub(crate) const REGISTRY: &str = r#"
[[feeds]]
id = "base"
source = "fixture"
venue = "test"
instrument = "BTC"
dataset = "candles"
interval_minutes = 5
timezone = "UTC"
start = "2024-01-01"
session = [{ weekdays = [4], open_minute = 0, close_minute = 20 }]
archive = "base.json"
format = "timestamp_rows"
fetcher = "noop"

[[feeds]]
id = "derived"
source = "fixture"
venue = "test"
instrument = "BTC"
dataset = "candles"
interval_minutes = 10
timezone = "UTC"
start = "2024-01-01"
session = [{ weekdays = [4], open_minute = 0, close_minute = 20 }]
parent = "base"
"#;

#[test]
fn month_edges_sessions_and_derived_gaps() -> Result<()> {
    let registry = Registry::parse(REGISTRY)?;
    let period = Period::parse("2024-02")?;
    let (start, end) = period.bounds();
    let buckets = registry
        .coverage("base", period, i64::MAX, |_| {
            Ok([start - 5, start, start + 5, start + 10, end].into())
        })?
        .buckets;
    assert_eq!(buckets.expected.len(), 20);
    assert_eq!(buckets.covered, [start, start + 5, start + 10]);
    assert_eq!(buckets.gaps.first(), Some(&(start + 15)));
    let derived = registry
        .coverage("derived", period, i64::MAX, |_| {
            Ok([start, start + 5, start + 10].into())
        })?
        .buckets;
    assert_eq!(derived.expected.len(), 10);
    assert_eq!(derived.covered, [start]);
    assert_eq!(derived.gaps.first(), Some(&(start + 10)));
    assert_eq!(date("2024-03-01")? - start, 29 * 1440);
    assert!(date("2023-02-29").is_err());
    Ok(())
}

#[test]
fn jobs_enforce_transitions_and_deduplicate() -> Result<()> {
    let queue = Queue::new(Connection::open_in_memory()?)?;
    let period = Period::parse("2024-02")?;
    let first = queue.enqueue("base", period, 2)?;
    assert_eq!(queue.enqueue("base", period, 2)?, first);
    assert!(queue.progress(first, 1).is_err());
    assert_eq!(queue.claim()?.map(|job| job.id), Some(first));
    assert_eq!(queue.enqueue("base", period, 2)?, first);
    queue.progress(first, 1)?;
    assert!(queue.progress(first, 0).is_err());
    assert!(queue.progress(first, 3).is_err());
    queue.finish(first, Some("fixture failure"))?;
    let job = queue.list()?.pop().ok_or("missing job")?;
    assert_eq!(
        (job.state.as_str(), job.buckets_done, job.error.as_deref()),
        ("failed", 1, Some("fixture failure"))
    );
    assert_ne!(queue.enqueue("base", period, 2)?, first);
    Ok(())
}

#[test]
fn requests_reject_cross_origin_and_unknown_fields() -> Result<()> {
    let registry = Registry::parse(REGISTRY)?;
    let queue = Queue::new(Connection::open_in_memory()?)?;
    let api = Api {
        registry,
        root: PathBuf::new(),
        queue,
        min_free_bytes: 0,
    };
    let request = |origin: &str, body: &str| {
        let header = format!(
            "POST /api/feeds/base/sync HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}",
            body.len()
        );
        api.respond(&header, body.as_bytes(), "127.0.0.1:8080").0
    };
    assert_eq!(
        request("http://attacker.example", r#"{"period":"2024-02"}"#),
        403
    );
    assert_eq!(
        request(
            "http://127.0.0.1:8080",
            r#"{"period":"2024-02","path":"bad"}"#
        ),
        400
    );
    let body = br#"{"period":"2024-02"}"#;
    let valid = format!(
        "HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nOrigin: http://127.0.0.1:8080\r\nContent-Type: application/json\r\nContent-Length: {}",
        body.len()
    );
    let sync = |id: &str, headers: &str| {
        let header = format!("POST /api/feeds/{id}/sync {headers}");
        api.respond(&header, body, "127.0.0.1:8080").0
    };
    assert_eq!(sync("unknown", &valid), 404);
    assert_eq!(sync("derived", &valid), 409);
    assert_eq!(
        sync(
            "base",
            &valid.replacen("Host: 127.0.0.1:8080", "Host: attacker.example", 1)
        ),
        403
    );
    assert_eq!(
        sync("base", &format!("{valid}\r\nhost: attacker.example")),
        400
    );
    assert_eq!(
        sync("base", &format!("{valid}\r\nTransfer-Encoding: chunked")),
        400
    );
    assert!(api.queue.list()?.is_empty());
    assert_eq!(
        request("http://127.0.0.1:8080", r#"{"period":"2024-02"}"#),
        202
    );
    assert_eq!(
        request("http://127.0.0.1:8080", r#"{"period":"2024-02"}"#),
        202
    );
    assert_eq!(api.queue.list()?.len(), 1);
    Ok(())
}

#[test]
fn api_reads_archive_and_noop_cannot_create_coverage() -> Result<()> {
    let registry = Registry::parse(REGISTRY)?;
    let queue = Queue::new(Connection::open_in_memory()?)?;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let api = Api {
        registry,
        root,
        queue,
        min_free_bytes: 0,
    };
    let get = |path| {
        api.respond(
            &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:8080"),
            b"",
            "127.0.0.1:8080",
        )
    };
    let detail = "/api/feeds/derived?period=2024-02";
    let (code, before) = get(detail);
    assert_eq!(code, 200);
    assert_eq!(before.get("covered_count"), Some(&serde_json::json!(1)));
    let (code, filtered) = get("/api/feeds?venue=other&period=2024-02");
    assert_eq!(code, 200);
    assert_eq!(filtered, serde_json::json!({"feeds": []}));
    assert_eq!(get("/api/feeds?period=2024-02&period=2024-03").0, 400);

    let period = Period::parse("2024-02")?;
    let id = api.queue.enqueue("base", period, 20)?;
    assert!(api.run_next()?);
    let first = api.queue.list()?.pop().ok_or("missing job")?;
    assert_eq!(
        (first.id, first.state.as_str(), first.buckets_done),
        (id, "done", 20)
    );
    let after = get(detail).1;
    assert_eq!(after.get("buckets"), before.get("buckets"));
    assert_eq!(after.get("last_bucket_end"), before.get("last_bucket_end"));
    let (code, health) = get("/api/health");
    assert_eq!((code, health), (200, serde_json::json!({"feeds": []})));
    assert_eq!(before.get("follow_state"), Some(&serde_json::json!("n/a")));
    assert_eq!(
        before.get("last_bucket_end"),
        Some(&serde_json::json!(1706746200000i64))
    );
    assert_eq!(
        before.get("ingest_latency_p95_ms"),
        Some(&serde_json::Value::Null)
    );
    Ok(())
}

#[test]
fn committed_registry_parses() -> Result<()> {
    let registry = Registry::parse(include_str!("../../../config/data-feeds.toml"))?;
    assert!(registry.0.contains_key("hl-btc-1h"));
    Ok(())
}

#[test]
fn fetched_window_metrics_are_durable_and_report_measured_values() -> Result<()> {
    use crate::freshness::FetchedWindow;

    let registry = Registry::parse(REGISTRY)?;
    let queue = Queue::new(Connection::open_in_memory()?)?;
    let period = Period::parse("2024-02")?;
    let (start, _) = period.bounds();
    queue.enqueue("base", period, 20)?;
    let job = queue.claim()?.ok_or("missing job")?;
    let end = start + 5;
    let window = FetchedWindow {
        start,
        end,
        retrieved_at_ms: end * 60_000 + 2200,
        source_rtt_ms: 77,
        last_candle_end_ms: None,
    };
    queue.record_window(&job, 5, window)?;
    queue.progress(job.id, 20)?;
    queue.finish(job.id, None)?;
    assert!(queue.record_window(&job, 5, window).is_err());
    let api = Api {
        registry,
        root: PathBuf::new(),
        queue,
        min_free_bytes: 0,
    };
    let (code, body) = api.respond(
        "GET /api/feeds/base?period=2024-02 HTTP/1.1\r\nHost: 127.0.0.1:8080",
        b"",
        "127.0.0.1:8080",
    );
    assert_eq!(code, 200);
    assert_eq!(
        body.get("follow_state"),
        Some(&serde_json::json!("not following"))
    );
    assert_eq!(
        body.get("last_bucket_end"),
        Some(&serde_json::json!(end * 60_000))
    );
    assert_eq!(
        body.get("ingest_latency_p50_ms"),
        Some(&serde_json::json!(2200))
    );
    assert_eq!(body.get("source_rtt_ms"), Some(&serde_json::json!(77)));
    Ok(())
}

#[test]
fn serve_options_require_numeric_loopback_or_tailnet() {
    use crate::ServeOptions;
    for bind in [
        "127.0.0.1:8080",
        "[::1]:8080",
        "100.64.0.1:8080",
        "100.127.255.255:8080",
        "[fd7a:115c:a1e0::1]:8080",
    ] {
        assert!(ServeOptions::parse([bind.into()]).is_ok(), "{bind}");
    }
    for bind in [
        "localhost:8080",
        "100.63.255.255:8080",
        "100.128.0.0:8080",
        "[fd7a:115c:a1e1::1]:8080",
        "192.168.1.1:8080",
        "0.0.0.0:8080",
        "[::]:8080",
    ] {
        assert!(ServeOptions::parse([bind.into()]).is_err(), "{bind}");
    }
    assert!(
        ServeOptions::parse([
            "0.0.0.0:8080".into(),
            "--allow-wildcard".into(),
            "--allowed-host".into(),
            "glitch.droak.sh".into()
        ])
        .is_ok()
    );
    assert!(
        ServeOptions::parse(["--allowed-host".into(), "https://glitch.droak.sh".into()]).is_err()
    );
}

const COINBASE_REGISTRY: &str = r#"
[[feeds]]
id = "cb-test"
venue = "coinbase"
source = "coinbase-exchange"
instrument = "BTC-USD"
dataset = "candles"
interval_minutes = 1
timezone = "UTC"
start = "2024-02-29"
fetcher = "coinbase_candles"
byte_budget = 4194304
"#;

#[test]
fn coinbase_runner_resumes_and_counts_empty_windows_without_inventing_candles() -> Result<()> {
    use glitch_collect::{Error, coinbase::PageResponse};

    let root = tempfile::tempdir()?;
    let registry = Registry::parse(COINBASE_REGISTRY)?;
    let api = Api {
        registry,
        root: root.path().into(),
        queue: Queue::new(Connection::open_in_memory()?)?,
        min_free_bytes: 0,
    };
    let period = Period::parse("2024-02")?;
    let empty = include_bytes!("../../glitch-collect/tests/fixtures/coinbase/empty.json");
    let archived_end = u64::try_from(period.bounds().1)? * 60_000;
    let mut attempts = 0;
    let body = br#"{"period":"2024-02"}"#;
    let (status_code, _) = api.respond(
        &format!("POST /api/feeds/cb-test/sync HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nContent-Type: application/json\r\nContent-Length: {}", body.len()),
        body,
        "localhost",
    );
    assert_eq!(status_code, 202);
    api.run_next_with(|_| {
        attempts += 1;
        if attempts == 2 {
            return Err(Error::RateLimited);
        }
        Ok(PageResponse {
            received_ms: archived_end + 5_000,
            round_trip_ms: 17,
            bytes: empty.to_vec(),
        })
    })?;
    assert_eq!(attempts, 2);
    let status = || {
        api.respond(
            "GET /api/feeds/cb-test?period=2024-02 HTTP/1.1\r\nHost: localhost",
            b"",
            "localhost",
        )
        .1
    };
    let first = status();
    assert_eq!(first.get("status"), Some(&serde_json::json!("failed")));
    assert_eq!(first.get("covered_count"), Some(&serde_json::json!(300)));
    assert_eq!(first.get("last_bucket_end"), Some(&serde_json::json!(null)));
    assert_eq!(
        first.pointer("/jobs/0/buckets_done"),
        Some(&serde_json::json!(300))
    );

    api.queue.enqueue("cb-test", period, 1440)?;
    attempts = 0;
    api.run_next_with(|_| {
        attempts += 1;
        Ok(PageResponse {
            received_ms: archived_end + 5_000,
            round_trip_ms: 17,
            bytes: empty.to_vec(),
        })
    })?;
    assert_eq!(attempts, 4);
    let done = status();
    assert_eq!(done.get("status"), Some(&serde_json::json!("complete")));
    assert_eq!(done.get("covered_count"), Some(&serde_json::json!(1440)));
    assert_eq!(done.get("last_bucket_end"), Some(&serde_json::json!(null)));
    assert_eq!(done.get("source_rtt_ms"), Some(&serde_json::json!(17)));

    api.queue.enqueue("cb-test", period, 1440)?;
    api.run_next_with(|_| Err(Error::BudgetExhausted))?;
    assert_eq!(
        status().pointer("/jobs/0/state"),
        Some(&serde_json::json!("done"))
    );
    assert_eq!(api.queue.windows("cb-test")?.len(), 5);
    Ok(())
}

#[test]
fn coinbase_runner_rejects_bad_rows_and_enforces_storage_limits() -> Result<()> {
    use glitch_collect::coinbase::PageResponse;

    for (floor, budget, fixture, expected_error) in [
        (u64::MAX, 4194304, "[]", "below the declared floor"),
        (0, 1, "[]", "remaining archive byte budget"),
        (
            0,
            4194304,
            include_str!("../../glitch-collect/tests/fixtures/coinbase/malformed.json"),
            "was quarantined",
        ),
    ] {
        let root = tempfile::tempdir()?;
        let registry = Registry::parse(&COINBASE_REGISTRY.replace("4194304", &budget.to_string()))?;
        let api = Api {
            registry,
            root: root.path().into(),
            queue: Queue::new(Connection::open_in_memory()?)?,
            min_free_bytes: floor,
        };
        let period = Period::parse("2024-02")?;
        api.queue.enqueue("cb-test", period, 1440)?;
        let mut requests = 0;
        api.run_next_with(|page| {
            requests += 1;
            Ok(PageResponse {
                received_ms: page.window().end * 1_000,
                round_trip_ms: 20,
                bytes: fixture.as_bytes().to_vec(),
            })
        })?;
        let job = api.queue.list()?.pop().ok_or("missing job")?;
        assert_eq!(job.state, "failed");
        assert_eq!(job.buckets_done, 0);
        assert!(
            job.error
                .as_deref()
                .is_some_and(|error| error.contains(expected_error))
        );
        assert!(api.queue.windows("cb-test")?.is_empty());
        assert_eq!(requests, usize::from(floor == 0));
    }
    Ok(())
}

#[test]
fn same_feed_months_do_not_run_concurrently() -> Result<()> {
    let queue = Queue::new(Connection::open_in_memory()?)?;
    let january = Period::parse("2024-01")?;
    let february = Period::parse("2024-02")?;
    let first = queue.enqueue("coinbase", january, 1)?;
    let second = queue.enqueue("coinbase", february, 1)?;
    let other = queue.enqueue("other", january, 1)?;
    assert_eq!(queue.claim()?.map(|job| job.id), Some(first));
    assert_eq!(queue.claim()?.map(|job| job.id), Some(other));
    assert!(queue.claim()?.is_none());
    queue.finish(first, Some("interrupted"))?;
    assert_eq!(queue.claim()?.map(|job| job.id), Some(second));
    Ok(())
}

#[test]
fn coinbase_stale_uses_the_most_recent_completed_day() {
    use crate::{coinbase::stale, coverage::DAY, freshness::MINUTE_MS};

    let completed_day_end = 10 * DAY * MINUTE_MS;
    let now = completed_day_end + 300 * MINUTE_MS;
    assert!(stale(now, None));
    assert!(stale(now, Some(completed_day_end - DAY * MINUTE_MS)));
    assert!(!stale(now, Some(completed_day_end - MINUTE_MS)));
}
