#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::path::Path;

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;
use crate::{Queue, Registry};

const RPC_KEY: &str = "secret-provider-key";

fn api(root: &Path) -> Api {
    let mut sources = Sources::load(None).unwrap();
    sources.endpoints = Endpoints::load(root).unwrap();
    Api {
        registry: Registry::parse(include_str!("../../../config/data-feeds.toml")).unwrap(),
        root: root.to_path_buf(),
        queue: Queue::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
        min_free_bytes: 0,
        markets: None,
        live_sources: Some(sources),
        news: None,
    }
}

fn send(api: &Api, method: &str, path: &str, body: Option<&str>) -> (u16, Value) {
    let body = body.unwrap_or_default();
    let header = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nContent-Type: application/json\r\nContent-Length: {}",
        body.len()
    );
    api.respond(&header, body.as_bytes(), "localhost")
}

fn put(api: &Api, id: &str, endpoint: &str) -> (u16, Value) {
    let body = json!({"endpoint": endpoint}).to_string();
    send(api, "PUT", &format!("/api/services/{id}"), Some(&body))
}

fn service<'a>(list: &'a Value, id: &str) -> &'a Value {
    list["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|service| service["id"] == id)
        .unwrap()
}

#[test]
fn lists_every_service_with_redacted_endpoints() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join(FILE_NAME),
        json!({"endpoints": {RPC_ETHEREUM: format!("https://eth.example.com/v2/{RPC_KEY}")}})
            .to_string(),
    )
    .unwrap();
    let (status, list) = send(&api(root.path()), "GET", "/api/services", None);
    assert_eq!(status, 200);
    assert!(!list.to_string().contains(RPC_KEY));
    let ids: Vec<_> = list["services"]
        .as_array()
        .unwrap()
        .iter()
        .map(|service| service["id"].as_str().unwrap())
        .collect();
    let expected: Vec<_> = SERVICES.iter().map(|service| service.id).collect();
    assert_eq!(ids, expected);
    assert_eq!(list["spec"], SPEC);
    let rpc = service(&list, RPC_ETHEREUM);
    assert_eq!(rpc["endpoint"], "https://eth.example.com/…");
    assert_eq!(
        rpc["default_endpoint"],
        "https://ethereum-rpc.publicnode.com/"
    );
    assert_eq!(rpc["custom"], true);
    assert_eq!(rpc["protocol"], "rpc");
    assert_eq!(rpc["status"], "disabled");
    let execution = service(&list, EXECUTION);
    assert_eq!(
        (
            &execution["endpoint"],
            &execution["applies"],
            &execution["editable"]
        ),
        (&Value::Null, &json!("restart"), &json!(true))
    );
    assert_eq!(service(&list, "news")["editable"], false);
    assert_eq!(service(&list, "news")["status"], "disabled");
    assert_eq!(service(&list, "feeds-api")["status"], "live");
    assert_eq!(service(&list, WS_BINANCE_USD_M)["spec"], WS_BINANCE_USD_M);
}

#[test]
fn replacement_is_persisted_reloaded_and_reset() {
    let root = tempfile::tempdir().unwrap();
    let api = api(root.path());
    let endpoint = "wss://binance-relay.example.com/stream";
    let (status, saved) = put(&api, WS_BINANCE_SPOT, endpoint);
    assert_eq!(status, 200);
    assert_eq!(saved["service"]["custom"], true);
    assert_eq!(
        saved["service"]["endpoint"],
        "wss://binance-relay.example.com/…"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(root.path().join(FILE_NAME))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert!(!root.path().join("services.json.tmp").exists());
    let reloaded = Endpoints::load(root.path()).unwrap();
    assert_eq!(reloaded.active(WS_BINANCE_SPOT), endpoint);
    assert_eq!(
        put(&api, RPC_ETHEREUM, "https://eth.example.com/v2?key=abc").0,
        200
    );

    let (status, reset) = send(
        &api,
        "DELETE",
        &format!("/api/services/{WS_BINANCE_SPOT}"),
        None,
    );
    assert_eq!(status, 200);
    assert_eq!(reset["service"]["custom"], false);
    assert_eq!(
        reset["service"]["endpoint"],
        reset["service"]["default_endpoint"]
    );
    let reloaded = Endpoints::load(root.path()).unwrap();
    assert_eq!(reloaded.custom(WS_BINANCE_SPOT), None);
    assert_eq!(
        reloaded.active(WS_BINANCE_SPOT),
        "wss://stream.binance.com:9443/stream"
    );
    assert!(reloaded.custom(RPC_ETHEREUM).is_some());
}

#[test]
fn rejects_invalid_requests_and_endpoints() {
    let root = tempfile::tempdir().unwrap();
    let api = api(root.path());
    let rejections = [
        (
            "PUT",
            "/api/services/unknown",
            r#"{"endpoint":"wss://a.example.com"}"#,
            404,
        ),
        (
            "PUT",
            "/api/services/hyperliquid-ws/extra",
            r#"{"endpoint":"wss://a.example.com"}"#,
            404,
        ),
        (
            "PUT",
            "/api/services/news",
            r#"{"endpoint":"https://a.example.com"}"#,
            409,
        ),
        ("DELETE", "/api/services/feeds-api", "", 409),
        (
            "POST",
            "/api/services/hyperliquid-info/check",
            r#"{"endpoint":"https://a.example.com"}"#,
            409,
        ),
        (
            "PATCH",
            "/api/services/hyperliquid-ws",
            r#"{"endpoint":"wss://a.example.com"}"#,
            405,
        ),
        ("POST", "/api/services", "", 405),
        ("GET", "/api/services?group=Chain", "", 400),
        (
            "DELETE",
            "/api/services/hyperliquid-ws",
            r#"{"endpoint":"x"}"#,
            400,
        ),
        (
            "PUT",
            "/api/services/hyperliquid-ws",
            r#"{"endpoint":"wss://a.example.com","name":"x"}"#,
            400,
        ),
        (
            "PUT",
            "/api/services/hyperliquid-ws",
            r#"{"url":"wss://a.example.com"}"#,
            400,
        ),
        ("PUT", "/api/services/hyperliquid-ws", "not json", 400),
    ];
    for (method, path, body, expected) in rejections {
        let body = (!body.is_empty()).then_some(body);
        assert_eq!(
            send(&api, method, path, body).0,
            expected,
            "{method} {path}"
        );
    }
    let invalid = [
        (WS_HYPERLIQUID, "https://api.example.com/ws"),
        (WS_HYPERLIQUID, "ws://api.example.com/ws"),
        (WS_HYPERLIQUID, "wss://api.example.com/ws?token=1"),
        (WS_HYPERLIQUID, "wss://user:pass@api.example.com/ws"),
        (WS_HYPERLIQUID, "wss://api.example.com/ws#frag"),
        (WS_HYPERLIQUID, "wss://127.0.0.1/ws"),
        (WS_HYPERLIQUID, "wss://[::1]/ws"),
        (WS_HYPERLIQUID, "wss://localhost/ws"),
        (WS_HYPERLIQUID, "wss://node.local/ws"),
        (WS_HYPERLIQUID, "wss://192.168.1.4/ws"),
        (WS_HYPERLIQUID, " wss://api.example.com/ws"),
        (WS_HYPERLIQUID, ""),
        (RPC_ETHEREUM, "http://eth.example.com/"),
        (RPC_ETHEREUM, "https://10.1.2.3/"),
        (REST_BINANCE_SPOT, "https://api.example.com/?x=1"),
        (EXECUTION, "run/executor.sock"),
        (EXECUTION, "/tmp/../executor.sock"),
        (EXECUTION, "/tmp/run/"),
        (EXECUTION, "wss://exec.example.com/"),
    ];
    for (id, endpoint) in invalid {
        assert_eq!(put(&api, id, endpoint).0, 400, "{id} {endpoint:?}");
    }
    let long = format!("https://eth.example.com/{}", "a".repeat(MAX_ENDPOINT));
    assert_eq!(put(&api, RPC_ETHEREUM, &long).0, 400);
    assert_eq!(
        Endpoints::load(root.path()).unwrap().custom(WS_HYPERLIQUID),
        None
    );
    assert!(!root.path().join(FILE_NAME).exists());
}

#[test]
fn writes_need_json_same_origin_and_a_bounded_body() {
    let root = tempfile::tempdir().unwrap();
    let api = api(root.path());
    let body = r#"{"endpoint":"wss://a.example.com/ws"}"#;
    let without_type = format!(
        "PUT /api/services/hyperliquid-ws HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nContent-Length: {}",
        body.len()
    );
    assert_eq!(
        api.respond(&without_type, body.as_bytes(), "localhost").0,
        415
    );
    let cross_site = format!(
        "PUT /api/services/hyperliquid-ws HTTP/1.1\r\nHost: localhost\r\nOrigin: https://evil.example\r\nContent-Type: application/json\r\nContent-Length: {}",
        body.len()
    );
    assert_eq!(
        api.respond(&cross_site, body.as_bytes(), "localhost").0,
        403
    );
    let oversized = json!({"endpoint": "a".repeat(crate::http::SERVICE_BODY_LIMIT)}).to_string();
    assert_eq!(
        send(
            &api,
            "PUT",
            "/api/services/hyperliquid-ws",
            Some(&oversized)
        )
        .0,
        400
    );
}

#[test]
fn startup_rejects_an_unknown_read_only_or_invalid_entry() {
    let cases = [
        json!({"endpoints": {"unknown-service": "wss://a.example.com"}}),
        json!({"endpoints": {"news": "https://a.example.com"}}),
        json!({"endpoints": {RPC_ETHEREUM: format!("http://eth.example.com/{RPC_KEY}")}}),
        json!({"endpoints": {}, "extra": true}),
        json!({"endpoints": {WS_HYPERLIQUID: 1}}),
    ];
    for contents in cases {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(FILE_NAME), contents.to_string()).unwrap();
        let error = Endpoints::load(root.path()).err().unwrap().to_string();
        assert!(!error.contains(RPC_KEY), "{error}");
    }
}

#[test]
fn redaction_keeps_scheme_host_and_port_only() {
    assert_eq!(
        redact("https://eth.example.com/v2/key"),
        "https://eth.example.com/…"
    );
    assert_eq!(
        redact("https://eth.example.com/?apikey=1"),
        "https://eth.example.com/…"
    );
    assert_eq!(
        redact("wss://stream.binance.com:9443/stream"),
        "wss://stream.binance.com:9443/…"
    );
    assert_eq!(
        redact("https://eth.example.com"),
        "https://eth.example.com/"
    );
    assert_eq!(
        redact("https://[2606:4700::1]/key"),
        "https://[2606:4700::1]/…"
    );
    assert_eq!(
        redact("/run/glitch/executor.sock"),
        "/run/glitch/executor.sock"
    );
}

#[test]
fn probe_route_is_recognised_only_for_post_check() {
    assert!(is_probe("POST", "/api/services/ethereum-rpc/check"));
    assert!(!is_probe("PUT", "/api/services/ethereum-rpc/check"));
    assert!(!is_probe("POST", "/api/services/ethereum-rpc"));
    assert!(!is_probe("POST", "/api/services/a/b/check"));
}

#[cfg(unix)]
#[test]
fn execution_check_needs_a_unix_socket() {
    let root = tempfile::tempdir().unwrap();
    let api = api(root.path());
    let socket = root.path().join("exec.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let plain = root.path().join("plain");
    fs::write(&plain, "").unwrap();
    let check = |path: &Path| {
        let body = json!({"endpoint": path.to_str().unwrap()}).to_string();
        send(&api, "POST", "/api/services/execution/check", Some(&body))
    };
    let (status, passed) = check(&socket);
    assert_eq!((status, &passed["ok"]), (200, &json!(true)));
    assert_eq!(check(&plain).1["ok"], false);
    assert_eq!(check(&root.path().join("missing.sock")).1["ok"], false);
}

async fn http_server(listener: TcpListener, replies: Vec<String>) -> Vec<String> {
    let mut requests = Vec::new();
    for reply in replies {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = Vec::new();
        let mut chunk = [0; 4096];
        let body = loop {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0, "request closed early");
            buffer.extend_from_slice(&chunk[..read]);
            let text = String::from_utf8_lossy(&buffer).to_string();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .map(|value| value.parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if body.len() >= length {
                    break body.to_owned();
                }
            }
        };
        requests.push(body);
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
    }
    requests
}

async fn probe_rpc(chain: &str) -> (Vec<Value>, Vec<String>) {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/v2/key", listener.local_addr().unwrap());
    let replies = vec![
        json!({"jsonrpc": "2.0", "id": 1, "result": chain}).to_string(),
        json!({"jsonrpc": "2.0", "id": 1, "result": "0x1406f40"}).to_string(),
    ];
    let client = reqwest::Client::new();
    let (checks, requests) =
        tokio::join!(probe::rpc(&client, &url), http_server(listener, replies));
    let checks = checks
        .iter()
        .map(|check| serde_json::to_value(check).unwrap())
        .collect();
    (checks, requests)
}

#[tokio::test]
async fn rpc_probe_requires_mainnet_and_a_head_block() {
    let (checks, requests) = probe_rpc("0x1").await;
    assert!(checks.iter().all(|check| check["ok"] == true), "{checks:?}");
    assert_eq!(checks[1]["detail"], "head block 21000000");
    let methods: Vec<Value> = requests
        .iter()
        .map(|body| serde_json::from_str::<Value>(body).unwrap()["method"].clone())
        .collect();
    assert_eq!(methods, [json!("eth_chainId"), json!("eth_blockNumber")]);

    let (checks, _) = probe_rpc("0x89").await;
    assert_eq!(
        (&checks[0]["name"], &checks[0]["ok"]),
        (&json!("eth_chainId"), &json!(false))
    );
    assert_eq!(checks[1]["ok"], true);
}

#[tokio::test]
async fn depth_probe_requires_a_binance_snapshot() {
    for (reply, ok) in [
        (
            json!({"lastUpdateId": 7, "bids": [["10", "1"]], "asks": [["11", "1"]]}),
            true,
        ),
        (
            json!({"lastUpdateId": 7, "bids": [], "asks": [["11", "1"]]}),
            false,
        ),
        (json!({"code": -1121, "msg": "Invalid symbol."}), false),
    ] {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let url = format!("http://{}/api/v3/depth", listener.local_addr().unwrap());
        let client = reqwest::Client::new();
        let (checks, _) = tokio::join!(
            probe::depth(&client, &url),
            http_server(listener, vec![reply.to_string()])
        );
        assert_eq!(checks[0].ok, ok, "{reply}");
    }
}

#[test]
fn probe_client_refuses_plain_http_and_private_hosts() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = crate::evm_quotes::public_client(std::time::Duration::from_secs(2)).unwrap();
    for url in [
        "http://eth.example.com/",
        "https://localhost/",
        "https://127.0.0.1/",
    ] {
        let checks = runtime.block_on(probe::rpc(&client, url));
        assert!(checks.iter().all(|check| !check.ok), "{url}");
    }
}
