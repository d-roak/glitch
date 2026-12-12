use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::{Kind, Service};
use crate::markets::recordings::{Sources, stream};

const STREAM_DEADLINE: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE: usize = 256 * 1024;
const MAINNET: &str = "0x1";

#[derive(Serialize)]
pub(crate) struct Check {
    name: &'static str,
    pub(crate) ok: bool,
    detail: String,
}

impl Check {
    pub(crate) fn pass(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            ok: true,
            detail: detail.into(),
        }
    }

    pub(crate) fn fail(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            ok: false,
            detail: detail.into(),
        }
    }
}

pub(crate) fn run(service: &Service, sources: &Sources, endpoint: &str) -> Vec<Check> {
    if let Kind::Execution = service.kind() {
        return execution(endpoint);
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return vec![Check::fail("probe", "could not start the probe runtime")],
    };
    let http = || crate::evm_quotes::public_client(REQUEST_TIMEOUT);
    runtime.block_on(async {
        match service.kind() {
            Kind::EthereumRpc => match http() {
                Ok(client) => rpc(&client, endpoint).await,
                Err(_) => vec![Check::fail("probe", "could not build the HTTPS client")],
            },
            Kind::DepthSnapshot { usd_m, .. } => {
                let Some(instrument) = sources.probe_instrument("binance", Some(usd_m)) else {
                    return vec![Check::fail(
                        "depth snapshot",
                        "no instrument of this market is configured",
                    )];
                };
                match http() {
                    Ok(client) => {
                        depth(&client, &stream::depth_url(usd_m, &instrument, endpoint)).await
                    }
                    Err(_) => vec![Check::fail("probe", "could not build the HTTPS client")],
                }
            }
            Kind::Stream { venue, usd_m, .. } => {
                let Some(instrument) = sources.probe_instrument(venue, usd_m) else {
                    return vec![Check::fail(
                        "connect",
                        "no instrument of this venue is configured",
                    )];
                };
                let url = stream::ws_url(venue, &instrument, endpoint);
                match stream::public_client(&url, 0) {
                    Ok(client) => {
                        stream::probe(sources, venue, &instrument, client, STREAM_DEADLINE).await
                    }
                    Err(_) => vec![Check::fail(
                        "connect",
                        "endpoint is not a valid WebSocket URI",
                    )],
                }
            }
            Kind::Execution | Kind::Fixed { .. } => {
                vec![Check::fail("probe", "this service has no probe")]
            }
        }
    })
}

async fn call(client: &reqwest::Client, url: &str, method: &str) -> Result<Value, String> {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": []});
    let reply = bounded(
        client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string()),
    )
    .await?;
    let reply: Value =
        serde_json::from_slice(&reply).map_err(|_| "response is not JSON".to_owned())?;
    if reply.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || reply.get("id").and_then(Value::as_u64) != Some(1)
    {
        return Err("response is not a JSON-RPC 2.0 reply to id 1".into());
    }
    if reply.get("error").is_some() {
        return Err(format!("{method} returned a JSON-RPC error"));
    }
    reply
        .get("result")
        .cloned()
        .ok_or_else(|| format!("{method} reply has no result"))
}

async fn bounded(request: reqwest::RequestBuilder) -> Result<Vec<u8>, String> {
    let mut response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            "no response within 5 s".to_owned()
        } else {
            "connection, TLS or DNS check failed".to_owned()
        }
    })?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "response ended early".to_owned())?
    {
        if chunk.len() > MAX_RESPONSE - body.len() {
            return Err("response exceeds 256 KiB".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn quantity(value: &Value) -> Option<u64> {
    let digits = value.as_str()?.strip_prefix("0x")?;
    (!digits.is_empty() && digits.len() <= 16 && (digits == "0" || !digits.starts_with('0')))
        .then(|| u64::from_str_radix(digits, 16).ok())
        .flatten()
}

pub(super) async fn rpc(client: &reqwest::Client, url: &str) -> Vec<Check> {
    let chain = match call(client, url, "eth_chainId").await {
        Ok(Value::String(id)) if id == MAINNET => {
            Check::pass("eth_chainId", "0x1 (Ethereum mainnet)")
        }
        Ok(Value::String(id)) if quantity(&Value::String(id.clone())).is_some() => {
            Check::fail("eth_chainId", format!("{id} is not Ethereum mainnet (0x1)"))
        }
        Ok(_) => Check::fail("eth_chainId", "result is not a hex quantity"),
        Err(reason) => Check::fail("eth_chainId", reason),
    };
    let block = match call(client, url, "eth_blockNumber").await {
        Ok(result) => match quantity(&result) {
            Some(number) if number > 0 => {
                Check::pass("eth_blockNumber", format!("head block {number}"))
            }
            _ => Check::fail("eth_blockNumber", "result is not a positive hex quantity"),
        },
        Err(reason) => Check::fail("eth_blockNumber", reason),
    };
    vec![chain, block]
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    last_update_id: u64,
    bids: Vec<(String, String)>,
    asks: Vec<(String, String)>,
}

pub(super) async fn depth(client: &reqwest::Client, url: &str) -> Vec<Check> {
    let check = match bounded(client.get(url)).await {
        Ok(body) => match serde_json::from_slice::<Snapshot>(&body) {
            Ok(snapshot) if !snapshot.bids.is_empty() && !snapshot.asks.is_empty() => Check::pass(
                "depth snapshot",
                format!(
                    "update {} with {} bids and {} asks",
                    snapshot.last_update_id,
                    snapshot.bids.len(),
                    snapshot.asks.len()
                ),
            ),
            Ok(_) => Check::fail("depth snapshot", "book has an empty side"),
            Err(_) => Check::fail(
                "depth snapshot",
                "response is not a Binance depth snapshot (lastUpdateId, bids, asks)",
            ),
        },
        Err(reason) => Check::fail("depth snapshot", reason),
    };
    vec![check]
}

fn execution(endpoint: &str) -> Vec<Check> {
    if !endpoint.starts_with('/') {
        return vec![Check::pass(
            "endpoint",
            "https URL on a public host; the executor contract is checked when forwarding is enabled",
        )];
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        match std::fs::metadata(endpoint) {
            Ok(meta) if meta.file_type().is_socket() => {
                vec![Check::pass("socket", "Unix socket exists")]
            }
            Ok(_) => vec![Check::fail(
                "socket",
                "path exists but is not a Unix socket",
            )],
            Err(_) => vec![Check::fail("socket", "no Unix socket at this path")],
        }
    }
    #[cfg(not(unix))]
    vec![Check::fail(
        "socket",
        "Unix sockets are not supported on this platform",
    )]
}
