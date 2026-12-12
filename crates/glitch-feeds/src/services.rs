use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::{
    Result,
    evm_quotes::public_host,
    http::{Api, Response, error},
    markets::recordings::Sources,
};

pub(crate) mod probe;

const FILE_NAME: &str = "services.json";
const MAX_FILE_BYTES: u64 = 16 * 1024;
const MAX_ENDPOINT: usize = 2048;
const MAX_SOCKET_PATH: usize = 103;
const SPEC: &str = "reference/service-compatibility";

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Protocol {
    Rpc,
    Rest,
    Ws,
    Socket,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Applies {
    Live,
    Restart,
}

pub(crate) struct Service {
    pub(crate) id: &'static str,
    name: &'static str,
    group: &'static str,
    pub(crate) protocol: Protocol,
    applies: Applies,
    kind: Kind,
    note: Option<&'static str>,
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Stream {
        venue: &'static str,
        usd_m: Option<bool>,
        default: &'static str,
    },
    DepthSnapshot {
        usd_m: bool,
        default: &'static str,
    },
    EthereumRpc,
    Execution,
    Fixed {
        endpoint: Option<&'static str>,
        status: Fixed,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum Fixed {
    News,
    ThisServer,
    Unknown,
}

pub(crate) const WS_HYPERLIQUID: &str = "hyperliquid-ws";
pub(crate) const WS_COINBASE: &str = "coinbase-ws";
pub(crate) const WS_BITGET: &str = "bitget-ws";
pub(crate) const WS_BINANCE_SPOT: &str = "binance-spot-ws";
pub(crate) const WS_BINANCE_USD_M: &str = "binance-usdm-ws";
pub(crate) const REST_BINANCE_SPOT: &str = "binance-spot-rest";
pub(crate) const REST_BINANCE_USD_M: &str = "binance-usdm-rest";
pub(crate) const RPC_ETHEREUM: &str = "ethereum-rpc";
pub(crate) const EXECUTION: &str = "execution";

const ARCHIVE_NOTE: &str = "Archive provenance pins this URL. Archives fetched elsewhere would fail their identity check, so it cannot be replaced.";

pub(crate) const SERVICES: &[Service] = &[
    Service {
        id: WS_HYPERLIQUID,
        name: "Hyperliquid",
        group: "Market data",
        protocol: Protocol::Ws,
        applies: Applies::Live,
        kind: Kind::Stream {
            venue: "hyperliquid",
            usd_m: None,
            default: "wss://api.hyperliquid.xyz/ws",
        },
        note: None,
    },
    Service {
        id: WS_BINANCE_SPOT,
        name: "Binance spot",
        group: "Market data",
        protocol: Protocol::Ws,
        applies: Applies::Live,
        kind: Kind::Stream {
            venue: "binance",
            usd_m: Some(false),
            default: "wss://stream.binance.com:9443/stream",
        },
        note: Some("Combined-stream base URL. The recorder appends ?streams=…"),
    },
    Service {
        id: REST_BINANCE_SPOT,
        name: "Binance spot depth snapshots",
        group: "Market data",
        protocol: Protocol::Rest,
        applies: Applies::Live,
        kind: Kind::DepthSnapshot {
            usd_m: false,
            default: "https://api.binance.com",
        },
        note: Some("Seeds the Binance spot order book after each connect."),
    },
    Service {
        id: WS_BINANCE_USD_M,
        name: "Binance USD-M futures",
        group: "Market data",
        protocol: Protocol::Ws,
        applies: Applies::Live,
        kind: Kind::Stream {
            venue: "binance",
            usd_m: Some(true),
            default: "wss://fstream.binance.com/stream",
        },
        note: Some("Combined-stream base URL. The recorder appends ?streams=…"),
    },
    Service {
        id: REST_BINANCE_USD_M,
        name: "Binance USD-M depth snapshots",
        group: "Market data",
        protocol: Protocol::Rest,
        applies: Applies::Live,
        kind: Kind::DepthSnapshot {
            usd_m: true,
            default: "https://fapi.binance.com",
        },
        note: Some("Seeds the Binance USD-M order book after each connect."),
    },
    Service {
        id: WS_COINBASE,
        name: "Coinbase Exchange",
        group: "Market data",
        protocol: Protocol::Ws,
        applies: Applies::Live,
        kind: Kind::Stream {
            venue: "coinbase",
            usd_m: None,
            default: "wss://ws-feed.exchange.coinbase.com",
        },
        note: None,
    },
    Service {
        id: WS_BITGET,
        name: "Bitget",
        group: "Market data",
        protocol: Protocol::Ws,
        applies: Applies::Live,
        kind: Kind::Stream {
            venue: "bitget",
            usd_m: None,
            default: "wss://ws.bitget.com/v3/ws/public",
        },
        note: None,
    },
    Service {
        id: RPC_ETHEREUM,
        name: "Ethereum JSON-RPC",
        group: "Chain",
        protocol: Protocol::Rpc,
        applies: Applies::Live,
        kind: Kind::EthereumRpc,
        note: Some("Mainnet only. Reads pool state once per block."),
    },
    Service {
        id: "hyperliquid-info",
        name: "Hyperliquid info API",
        group: "Archives",
        protocol: Protocol::Rest,
        applies: Applies::Restart,
        kind: Kind::Fixed {
            endpoint: Some("https://api.hyperliquid.xyz/info"),
            status: Fixed::Unknown,
        },
        note: Some(ARCHIVE_NOTE),
    },
    Service {
        id: "coinbase-rest",
        name: "Coinbase Exchange REST",
        group: "Archives",
        protocol: Protocol::Rest,
        applies: Applies::Restart,
        kind: Kind::Fixed {
            endpoint: Some("https://api.exchange.coinbase.com"),
            status: Fixed::Unknown,
        },
        note: Some(ARCHIVE_NOTE),
    },
    Service {
        id: "binance-vision",
        name: "Binance public archive",
        group: "Archives",
        protocol: Protocol::Rest,
        applies: Applies::Restart,
        kind: Kind::Fixed {
            endpoint: Some("https://data.binance.vision"),
            status: Fixed::Unknown,
        },
        note: Some(ARCHIVE_NOTE),
    },
    Service {
        id: "news",
        name: "Crypto news poller",
        group: "News",
        protocol: Protocol::Rest,
        applies: Applies::Live,
        kind: Kind::Fixed {
            endpoint: None,
            status: Fixed::News,
        },
        note: Some("Each feed has its own URL. Edit them in Data › Feeds."),
    },
    Service {
        id: "feeds-api",
        name: "Data feeds API",
        group: "Platform",
        protocol: Protocol::Rest,
        applies: Applies::Restart,
        kind: Kind::Fixed {
            endpoint: Some("/api"),
            status: Fixed::ThisServer,
        },
        note: Some("This server."),
    },
    Service {
        id: EXECUTION,
        name: "Execution engine",
        group: "Execution",
        protocol: Protocol::Socket,
        applies: Applies::Restart,
        kind: Kind::Execution,
        note: Some("Not enabled by default. A Unix socket path or an https:// URL."),
    },
];

pub(crate) fn find(id: &str) -> Option<&'static Service> {
    SERVICES.iter().find(|service| service.id == id)
}

impl Service {
    pub(crate) const fn kind(&self) -> Kind {
        self.kind
    }

    const fn editable(&self) -> bool {
        !matches!(self.kind, Kind::Fixed { .. })
    }

    fn default_endpoint(&self, sources: &Sources) -> Option<String> {
        match self.kind {
            Kind::Stream { default, .. } | Kind::DepthSnapshot { default, .. } => {
                Some(default.into())
            }
            Kind::EthereumRpc => sources.ethereum_rpc().map(str::to_owned),
            Kind::Execution => None,
            Kind::Fixed { endpoint, .. } => endpoint.map(str::to_owned),
        }
    }

    fn status(&self, api: &Api, sources: &Sources) -> &'static str {
        match self.kind {
            Kind::Stream { venue, usd_m, .. } => sources.stream_state(venue, usd_m),
            Kind::EthereumRpc => {
                sources.stream_state(crate::markets::recordings::ethereum::VENUE, None)
            }
            Kind::Fixed {
                status: Fixed::News,
                ..
            } => api
                .news
                .as_ref()
                .map_or("disabled", crate::news::LiveNews::status),
            Kind::Fixed {
                status: Fixed::ThisServer,
                ..
            } => "live",
            Kind::DepthSnapshot { .. }
            | Kind::Execution
            | Kind::Fixed {
                status: Fixed::Unknown,
                ..
            } => "unknown",
        }
    }

    fn view(&self, api: &Api, sources: &Sources) -> Value {
        let default = self.default_endpoint(sources);
        let custom = sources.endpoints.custom(self.id);
        let active = custom.clone().or_else(|| default.clone());
        json!({
            "id": self.id,
            "name": self.name,
            "group": self.group,
            "protocol": self.protocol,
            "default_endpoint": default.as_deref().map(redact),
            "endpoint": active.as_deref().map(redact),
            "custom": custom.is_some(),
            "editable": self.editable(),
            "status": self.status(api, sources),
            "applies": self.applies,
            "spec": self.id,
            "note": self.note,
        })
    }
}

pub(crate) fn validate(protocol: Protocol, raw: &str) -> std::result::Result<(), &'static str> {
    if raw.is_empty()
        || raw.len() > MAX_ENDPOINT
        || raw.bytes().any(|byte| !byte.is_ascii_graphic())
    {
        return Err("endpoint must be 1 to 2048 printable characters without spaces");
    }
    if protocol == Protocol::Socket && raw.starts_with('/') {
        let path = Path::new(raw);
        return if raw.len() <= MAX_SOCKET_PATH
            && !raw.ends_with('/')
            && path
                .components()
                .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
        {
            Ok(())
        } else {
            Err("socket path must be absolute, at most 103 bytes, without . or .. segments")
        };
    }
    let url = Url::parse(raw).map_err(|_| "endpoint is not a valid URL")?;
    let scheme = if protocol == Protocol::Ws {
        "wss"
    } else {
        "https"
    };
    if url.scheme() != scheme {
        return Err(match protocol {
            Protocol::Ws => "WebSocket services need a wss:// URL",
            Protocol::Socket => "execution needs an absolute Unix socket path or an https:// URL",
            Protocol::Rpc | Protocol::Rest => "RPC and REST services need an https:// URL",
        });
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("credentials in the URL are not accepted; put a key in the path or query");
    }
    if url.fragment().is_some() {
        return Err("a URL fragment is not accepted");
    }
    if url.query().is_some() && protocol != Protocol::Rpc {
        return Err("a query string is accepted only for RPC endpoints");
    }
    if !url.host().is_some_and(public_host) {
        return Err("endpoint host must be a public DNS name or IP address");
    }
    Ok(())
}

pub(crate) fn redact(raw: &str) -> String {
    if raw.starts_with('/') {
        return raw.into();
    }
    let Ok(url) = Url::parse(raw) else {
        return "…".into();
    };
    let host = url.host_str().unwrap_or("…");
    let port = url
        .port()
        .map_or_else(String::new, |port| format!(":{port}"));
    let rest = if url.path() == "/" && url.query().is_none() {
        ""
    } else {
        "…"
    };
    format!("{}://{host}{port}/{rest}", url.scheme())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredFile {
    endpoints: BTreeMap<String, String>,
}

#[derive(Default)]
struct Store {
    path: Option<PathBuf>,
    custom: BTreeMap<String, String>,
}

#[derive(Clone, Default)]
pub(crate) struct Endpoints(Arc<RwLock<Store>>);

impl Endpoints {
    pub(crate) fn load(root: &Path) -> Result<Self> {
        let path = root.join(FILE_NAME);
        let mut custom = BTreeMap::new();
        match File::open(&path) {
            Ok(file) => {
                let mut text = String::new();
                file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text)?;
                if text.len() as u64 > MAX_FILE_BYTES {
                    return Err(format!("{} exceeds 16 KiB", path.display()).into());
                }
                let stored: StoredFile = serde_json::from_str(&text).map_err(|error| {
                    format!(
                        "invalid {} at line {} column {}",
                        path.display(),
                        error.line(),
                        error.column()
                    )
                })?;
                for (id, endpoint) in stored.endpoints {
                    let service = find(&id).ok_or_else(|| {
                        format!("{} names unknown service {id:?}", path.display())
                    })?;
                    if !service.editable() {
                        return Err(format!(
                            "{} replaces read-only service {id:?}",
                            path.display()
                        )
                        .into());
                    }
                    validate(service.protocol, &endpoint).map_err(|reason| {
                        format!(
                            "{} has an invalid endpoint for {id}: {reason}",
                            path.display()
                        )
                    })?;
                    drop(custom.insert(id, endpoint));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(Self(Arc::new(RwLock::new(Store {
            path: Some(path),
            custom,
        }))))
    }

    pub(crate) fn custom(&self, id: &str) -> Option<String> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .custom
            .get(id)
            .cloned()
    }

    pub(crate) fn active(&self, id: &str) -> String {
        self.custom(id).unwrap_or_else(|| {
            match find(id).map(Service::kind) {
                Some(Kind::Stream { default, .. } | Kind::DepthSnapshot { default, .. }) => default,
                _ => "",
            }
            .into()
        })
    }

    fn update(&self, id: &str, endpoint: Option<String>) -> Result<()> {
        let mut store = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let path = store
            .path
            .clone()
            .ok_or("services store was not loaded from an archive root")?;
        let mut next = store.custom.clone();
        match endpoint {
            Some(endpoint) => drop(next.insert(id.into(), endpoint)),
            None => drop(next.remove(id)),
        }
        let staged = path.with_extension("json.tmp");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut output = options.open(&staged)?;
        output.write_all(&serde_json::to_vec_pretty(&StoredFile {
            endpoints: next.clone(),
        })?)?;
        output.sync_all()?;
        drop(output);
        fs::rename(&staged, &path)?;
        store.custom = next;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn force(&self, id: &str, endpoint: &str) {
        drop(
            self.0
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .custom
                .insert(id.into(), endpoint.into()),
        );
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EndpointBody {
    endpoint: String,
}

pub(crate) fn is_probe(method: &str, path: &str) -> bool {
    method == "POST"
        && path
            .strip_prefix("/api/services/")
            .and_then(|rest| rest.strip_suffix("/check"))
            .is_some_and(|id| !id.contains('/'))
}

pub(crate) fn route(
    api: &Api,
    method: &str,
    path: &str,
    query: &str,
    json_body: bool,
    body: &[u8],
) -> Response {
    let Some(sources) = &api.live_sources else {
        return error(404, "services are unavailable without live sources");
    };
    if !query.is_empty() {
        return error(400, "service routes take no query");
    }
    if path == "/api/services" {
        if method != "GET" || !body.is_empty() {
            return error(405, "the service list is read-only; use /api/services/<id>");
        }
        let services: Vec<_> = SERVICES
            .iter()
            .map(|service| service.view(api, sources))
            .collect();
        return (200, json!({"services": services, "spec": SPEC}));
    }
    let Some(rest) = path.strip_prefix("/api/services/") else {
        return error(404, "unknown service route");
    };
    let (id, action) = rest.split_once('/').unwrap_or((rest, ""));
    let Some(service) = find(id) else {
        return error(404, "unknown service");
    };
    match (method, action) {
        ("PUT" | "DELETE", "") | ("POST", "check") => {}
        (_, "" | "check") => {
            return error(
                405,
                "use PUT or DELETE /api/services/<id>, or POST /api/services/<id>/check",
            );
        }
        _ => return error(404, "unknown service route"),
    }
    if !service.editable() {
        return error(409, "this service is read-only");
    }
    if method == "DELETE" {
        if !body.is_empty() {
            return error(400, "DELETE takes no body");
        }
        return match sources.endpoints.update(id, None) {
            Ok(()) => (200, json!({"service": service.view(api, sources)})),
            Err(failure) => internal(&*failure),
        };
    }
    if !json_body {
        return error(415, "expected application/json");
    }
    let Ok(EndpointBody { endpoint }) = serde_json::from_slice(body) else {
        return error(400, "expected {\"endpoint\": string} and no other fields");
    };
    if let Err(reason) = validate(service.protocol, &endpoint) {
        return error(400, reason);
    }
    if action == "check" {
        let checks = probe::run(service, sources, &endpoint);
        let ok = !checks.is_empty() && checks.iter().all(|check| check.ok);
        return (200, json!({"ok": ok, "checks": checks}));
    }
    match sources.endpoints.update(id, Some(endpoint)) {
        Ok(()) => (200, json!({"service": service.view(api, sources)})),
        Err(failure) => internal(&*failure),
    }
}

fn internal(failure: &dyn std::fmt::Display) -> Response {
    eprintln!("services store write failed: {failure}");
    error(500, "could not save services.json")
}

#[cfg(test)]
#[path = "services_test.rs"]
mod tests;
