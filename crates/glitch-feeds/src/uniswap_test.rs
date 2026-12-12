#![allow(clippy::indexing_slicing)]

use rusqlite::Connection;
use serde_json::Value;

use super::*;
use crate::{Api, Remote, coverage::Registry, http::Response, queue::Queue};

const POOL: &str = "0x88e6a0c2ddd26feeb64f039a2c41296fcb3f5640";
const ENDPOINT: &str = "https://subgraph.example.org/uniswap/v3";
const DECEMBER_FIRST: i64 = 1_796_083_200;
const PAYLOAD: &str = r#"{"data":{"_meta":{"block":{"number":24012345,"timestamp":1796256011}},"poolDayDatas":[{"date":1796083200,"pool":{"id":"0x88e6a0c2ddd26feeb64f039a2c41296fcb3f5640"},"open":"3089.512276412398102935","high":"3141.87734","low":"3051.0042","close":"3120.44","volumeUSD":"214533711.0921"},{"date":1796169600,"pool":{"id":"0x88e6a0c2ddd26feeb64f039a2c41296fcb3f5640"},"open":"3120.44","high":"3133.1","low":"3007.95","close":"3011.2","volumeUSD":"0"}]}}"#;

fn window() -> (i64, i64) {
    (DECEMBER_FIRST / 60, DECEMBER_FIRST / 60 + 2 * DAY)
}

fn parsed(payload: &str) -> std::result::Result<Vec<i64>, Quarantine> {
    let (start, end) = window();
    parse(payload.as_bytes(), POOL, start, end)
}

#[test]
fn parses_pool_days_into_validated_day_starts() -> Result<()> {
    let days = parsed(PAYLOAD)?;
    assert_eq!(days, [DECEMBER_FIRST / 60, DECEMBER_FIRST / 60 + DAY]);
    Ok(())
}

#[test]
fn rejects_each_malformed_pool_day_response() {
    let cases = [
        (
            r#"{"errors":[{"message":"auth error: missing authorization header"}]}"#.to_owned(),
            "auth error",
        ),
        (
            PAYLOAD.replace("0x88e6", "0x99e6"),
            "unexpected pool identifier",
        ),
        (
            PAYLOAD.replace("1796169600", "1796169601"),
            "unexpected date",
        ),
        (PAYLOAD.replace("1796169600", "1796083200"), "row order"),
        (
            PAYLOAD.replace("1796169600", "1796256000"),
            "unexpected date",
        ),
        (
            PAYLOAD.replace(r#""3120.44","volumeUSD""#, r#""3.12e3","volumeUSD""#),
            "malformed decimal",
        ),
        (
            PAYLOAD.replace(r#""volumeUSD":"0""#, r#""volumeUSD":"-1""#),
            "malformed decimal",
        ),
        (
            PAYLOAD.replace(r#""high":"3133.1""#, r#""high":"3100""#),
            "valid OHLC",
        ),
        (
            PAYLOAD.replace(r#""low":"3007.95""#, r#""low":"0""#),
            "valid OHLC",
        ),
        (
            PAYLOAD.replace("1796256011", "1796255999"),
            "indexed only through",
        ),
        (
            PAYLOAD.replace(r#","timestamp":1796256011"#, r#","timestamp":null"#),
            "indexed block timestamp",
        ),
        (
            PAYLOAD.replace(r#""volumeUSD":"0""#, r#""volumeUSD":"0","txCount":"1""#),
            "unexpected response shape",
        ),
        ("not json".to_owned(), "not JSON"),
    ];
    for (payload, reason) in cases {
        let error = parsed(&payload).err().map(|error| error.to_string());
        assert!(
            error.as_deref().is_some_and(|text| text.contains(reason)),
            "{reason}: {error:?}"
        );
    }
}

#[test]
fn requests_cover_whole_days_within_one_page() -> Result<()> {
    let (start, end) = window();
    let body: Value = serde_json::from_slice(&request(POOL, start, end)?)?;
    assert_eq!(
        body["variables"],
        json!({"pool": POOL, "start": DECEMBER_FIRST, "end": DECEMBER_FIRST + 2 * DAY_SECONDS})
    );
    assert!(request(POOL, start + 1, end).is_err());
    assert!(request(POOL, start, start).is_err());
    assert!(request(POOL, start, start + 32 * DAY).is_err());
    Ok(())
}

fn api(root: &Path) -> Result<Api> {
    Ok(Api {
        registry: Registry::parse("feeds = []")?,
        root: root.to_path_buf(),
        queue: Queue::new(Connection::open_in_memory()?)?,
        min_free_bytes: 0,
        markets: None,
        live_sources: None,
        news: None,
    })
}

fn call(api: &Api, method: &str, path: &str, body: &Value) -> Response {
    let body = if body.is_null() {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    api.respond(
        &format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nContent-Type: application/json\r\nContent-Length: {}",
            body.len()
        ),
        &body,
        "localhost",
    )
}

fn create(api: &Api, id: &str, endpoint: Option<&str>) -> u16 {
    let mut definition = json!({
        "id": id, "connector": "uniswap_v3", "instrument": POOL,
        "interval_minutes": 1440, "start": "2026-11-01",
    });
    if let Some(endpoint) = endpoint {
        definition["endpoint"] = json!(endpoint);
    }
    call(api, "POST", "/api/feeds", &definition).0
}

#[test]
fn feeds_require_a_public_subgraph_endpoint() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    let (_, connectors) = call(&api, "GET", "/api/connectors", &Value::Null);
    let uniswap = connectors["connectors"]
        .as_array()
        .and_then(|list| list.iter().find(|item| item["kind"] == "uniswap_v3"))
        .ok_or("missing Uniswap connector")?;
    let schema = &uniswap["params_schema"];
    assert!(
        schema["required"]
            .as_array()
            .is_some_and(|list| list.contains(&json!("endpoint")))
    );
    assert_eq!(
        schema["properties"]["instrument"]["pattern"],
        "^0x[0-9a-f]{40}$"
    );
    assert_eq!(create(&api, "user-pool", None), 400);
    for endpoint in [
        "http://subgraph.example.org/v3",
        "https://user:secret@subgraph.example.org/v3",
        "https://subgraph.example.org/v3?api_key=secret",
        "https://subgraph.example.org/v3#fragment",
        "https://subgraph.example.org:8443/v3",
        "https://127.0.0.1/v3",
        "https://subgraph.localhost/v3",
        "https://intranet/v3",
    ] {
        assert_eq!(create(&api, "user-pool", Some(endpoint)), 400, "{endpoint}");
    }
    let mixed_case = call(
        &api,
        "POST",
        "/api/feeds",
        &json!({"id": "user-pool", "connector": "uniswap_v3", "instrument": POOL.to_uppercase().replace("0X", "0x"),
            "interval_minutes": 1440, "start": "2026-11-01", "endpoint": ENDPOINT}),
    );
    assert_eq!(mixed_case.0, 400);
    assert_eq!(create(&api, "user-pool", Some(ENDPOINT)), 201);
    Ok(())
}

#[test]
fn endpoint_edits_stop_at_the_first_sync_and_days_gain_coverage() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    assert_eq!(
        create(&api, "user-pool", Some("https://old.example.org/v3")),
        201
    );
    let item = "/api/feeds/user-pool";
    assert_eq!(
        call(
            &api,
            "PATCH",
            item,
            &json!({"endpoint": "https://127.0.0.1/v3"})
        )
        .0,
        400
    );
    assert_eq!(
        call(
            &api,
            "PATCH",
            item,
            &json!({"endpoint": ENDPOINT, "enabled": true})
        )
        .0,
        400
    );
    assert_eq!(
        call(
            &api,
            "PATCH",
            "/api/feeds/user-none",
            &json!({"endpoint": ENDPOINT})
        )
        .0,
        404
    );
    assert_eq!(
        call(&api, "PATCH", item, &json!({"endpoint": ENDPOINT})).0,
        200
    );
    let period = json!({"period": "2026-12-01..2026-12-02"});
    assert_eq!(
        call(&api, "POST", "/api/feeds/user-pool/sync", &period).0,
        202
    );
    let remote = Remote {
        hyperliquid: Box::new(|_| Err(std::io::Error::other("unexpected Hyperliquid call").into())),
        subgraph: Box::new(|url, body| {
            assert_eq!(url.as_str(), ENDPOINT);
            let sent: Value = serde_json::from_slice(&body)?;
            assert_eq!(sent["variables"]["pool"], POOL);
            Ok(PAYLOAD.as_bytes().to_vec())
        }),
    };
    assert!(api.run_next_checked(
        |_| Err(CollectError::InvalidCoinbaseRequest),
        |_, _, _| Err("unexpected Binance call".into()),
        remote,
        || Ok(()),
    )?);
    let (_, detail) = call(
        &api,
        "GET",
        "/api/feeds/user-pool?period=2026-12-01..2026-12-02",
        &Value::Null,
    );
    assert_eq!(detail["status"], "complete");
    assert_eq!(detail["covered_count"], 2);
    assert_eq!(detail["feed"]["endpoint"], ENDPOINT);
    let manifest = root.path().join(format!(
        "feeds/uniswap/user-pool/1/{}-{}/manifest.json",
        DECEMBER_FIRST * 1000,
        (DECEMBER_FIRST + 2 * DAY_SECONDS) * 1000
    ));
    let manifest: Value = serde_json::from_slice(&fs::read(manifest)?)?;
    assert_eq!(manifest["status"], "validated");
    assert_eq!(manifest["pool_days"], 2);
    let (code, body) = call(
        &api,
        "PATCH",
        item,
        &json!({"endpoint": "https://new.example.org/v3"}),
    );
    assert_eq!(code, 409);
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|text| text.contains("new feed ID"))
    );
    Ok(())
}

#[test]
fn subgraph_errors_quarantine_the_job_and_keep_the_response() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    assert_eq!(create(&api, "user-pool", Some(ENDPOINT)), 201);
    let period = json!({"period": "2026-12-01..2026-12-02"});
    assert_eq!(
        call(&api, "POST", "/api/feeds/user-pool/sync", &period).0,
        202
    );
    let remote = Remote {
        hyperliquid: Box::new(|_| Err(std::io::Error::other("unexpected Hyperliquid call").into())),
        subgraph: Box::new(|_, _| {
            Ok(br#"{"errors":[{"message":"auth error: missing authorization header"}]}"#.to_vec())
        }),
    };
    assert!(api.run_next_checked(
        |_| Err(CollectError::InvalidCoinbaseRequest),
        |_, _, _| Err("unexpected Binance call".into()),
        remote,
        || Ok(()),
    )?);
    let job = api.queue.list()?.pop().ok_or("missing job")?;
    assert_eq!(job.state, "failed");
    assert!(job.quarantined);
    assert!(
        job.error
            .is_some_and(|error| error.contains("missing authorization header"))
    );
    assert!(api.queue.windows("user-pool")?.is_empty());
    Ok(())
}

#[test]
fn graphql_rate_limits_stop_the_feed_without_quarantine() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    assert_eq!(create(&api, "user-pool", Some(ENDPOINT)), 201);
    let period = json!({"period": "2026-12-01..2026-12-02"});
    assert_eq!(
        call(&api, "POST", "/api/feeds/user-pool/sync", &period).0,
        202
    );
    let remote = Remote {
        hyperliquid: Box::new(|_| Err(std::io::Error::other("unexpected Hyperliquid call").into())),
        subgraph: Box::new(|_, _| {
            Ok(
                br#"{"errors":[{"message":"Rate limited","extensions":{"code":"RATE_LIMITED"}}]}"#
                    .to_vec(),
            )
        }),
    };
    assert!(api.run_next_checked(
        |_| Err(CollectError::InvalidCoinbaseRequest),
        |_, _, _| Err("unexpected Binance call".into()),
        remote,
        || Ok(()),
    )?);
    let job = api.queue.list()?.pop().ok_or("missing job")?;
    assert_eq!(job.state, "failed");
    assert!(!job.quarantined);
    assert_eq!(
        job.error.as_deref(),
        Some(CollectError::RateLimited.to_string().as_str())
    );
    Ok(())
}
