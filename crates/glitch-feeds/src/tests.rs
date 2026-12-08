use super::*;
use crate::coverage::date;

const REGISTRY: &str = r#"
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
    let buckets = registry.covered("base", period, |_| {
        Ok([start - 5, start, start + 5, start + 10, end].into())
    })?;
    assert_eq!(buckets.expected.len(), 20);
    assert_eq!(buckets.covered, [start, start + 5, start + 10]);
    assert_eq!(buckets.gaps.first(), Some(&(start + 15)));
    let derived = registry.covered("derived", period, |_| {
        Ok([start, start + 5, start + 10].into())
    })?;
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
    assert_eq!(get(detail).1, before);
    Ok(())
}

#[test]
fn committed_registry_parses() -> Result<()> {
    let registry = Registry::parse(include_str!("../../../config/data-feeds.toml"))?;
    assert!(registry.0.contains_key("hl-btc-1h"));
    Ok(())
}
