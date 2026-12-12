#![allow(clippy::indexing_slicing)]

use std::cell::Cell;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::*;
use crate::{Api, Remote, coverage::Registry, http::Response, queue::Queue};

const DAILY: &str = r#"[{"t":1796083200000,"T":1796169599999,"s":"BTC","i":"1d","o":"59588.0","c":"59670.0","h":"61495.0","l":"59248.0","v":"75296.90056","n":435820},{"t":1796169600000,"T":1796255999999,"s":"BTC","i":"1d","o":"59670.0","c":"58903.0","h":"60743.0","l":"58760.0","v":"39849.63633","n":331556}]"#;

const FUNDING: &str = r#"[
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0002445347","time":1796083200007},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0003520061","time":1796086800115},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0003267268","time":1796090400017},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0001192015","time":1796094000033},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0001405083","time":1796097600050},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0001908721","time":1796101200007},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0001618763","time":1796104800054},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0003350953","time":1796108400012},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0003436533","time":1796112000046},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0003947616","time":1796115600047},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0002891135","time":1796119200055},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0001403324","time":1796122800025},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0000607962","time":1796126400038},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0001479373","time":1796130000078},
{"coin":"BTC","fundingRate":"0.0000125","premium":"-0.0003534064","time":1796133600038},
{"coin":"BTC","fundingRate":"0.0000096898","premium":"-0.0004224818","time":1796137200023},
{"coin":"BTC","fundingRate":"0.000005186","premium":"-0.0004585116","time":1796140800056},
{"coin":"BTC","fundingRate":"-0.0000066976","premium":"-0.0005535805","time":1796144400054},
{"coin":"BTC","fundingRate":"-0.0000106906","premium":"-0.0005855251","time":1796148000050},
{"coin":"BTC","fundingRate":"-0.0000071661","premium":"-0.0005573285","time":1796151600002},
{"coin":"BTC","fundingRate":"0.0000074035","premium":"-0.0004407722","time":1796155200003},
{"coin":"BTC","fundingRate":"0.0000082226","premium":"-0.0004342191","time":1796158800022},
{"coin":"BTC","fundingRate":"0.00000968","premium":"-0.0004225598","time":1796162400024},
{"coin":"BTC","fundingRate":"0.0000094859","premium":"-0.000424113","time":1796166000061}
]"#;

const DECEMBER_FIRST_MS: u64 = 1_796_083_200_000;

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

fn request(api: &Api, method: &str, path: &str, body: &Value) -> Response {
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

fn create(api: &Api, id: &str, connector: &str, instrument: &str, interval: i64) -> u16 {
    request(
        api,
        "POST",
        "/api/feeds",
        &json!({
            "id": id, "connector": connector, "instrument": instrument,
            "interval_minutes": interval, "start": "2026-11-01",
        }),
    )
    .0
}

fn replay(
    api: &Api,
    body: &'static str,
    check: impl Fn(&Value) + 'static,
) -> Result<std::rc::Rc<Cell<u32>>> {
    let calls = std::rc::Rc::new(Cell::new(0));
    let counted = calls.clone();
    let remote = Remote {
        hyperliquid: Box::new(move |info| {
            counted.set(counted.get() + 1);
            let sent: Value = serde_json::to_value(info)?;
            check(&sent);
            Ok(RawResponse {
                status: 200,
                bytes: body.as_bytes().to_vec(),
                received_ms: u64::try_from(crate::now_ms().map_err(std::io::Error::other)?)
                    .map_err(std::io::Error::other)?,
                round_trip_ms: 41,
            })
        }),
        subgraph: Box::new(|_, _| Err(std::io::Error::other("unexpected subgraph call").into())),
    };
    assert!(api.run_next_checked(
        |_| Err(CollectError::InvalidCoinbaseRequest),
        |_, _, _| Err("unexpected Binance call".into()),
        remote,
        || Ok(()),
    )?);
    Ok(calls)
}

#[test]
fn connectors_list_hyperliquid_markets_and_reject_bad_definitions() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    let (code, body) = request(&api, "GET", "/api/connectors", &Value::Null);
    assert_eq!(code, 200);
    let connectors = body["connectors"].as_array().ok_or("missing connectors")?;
    let candles = connectors
        .iter()
        .find(|connector| connector["kind"] == "hyperliquid_candles")
        .ok_or("missing Hyperliquid candles")?;
    assert_eq!(candles["dataset"], "candles");
    assert_eq!(
        candles["params_schema"]["properties"]["interval_minutes"]["enum"],
        json!([1, 5, 15, 60, 240, 1440])
    );
    let funding = connectors
        .iter()
        .find(|connector| connector["kind"] == "hyperliquid_funding")
        .ok_or("missing Hyperliquid funding")?;
    assert_eq!(funding["dataset"], "funding");
    assert!(funding["params_schema"]["properties"]["endpoint"].is_null());

    assert_eq!(
        create(&api, "user-doge", "hyperliquid_candles", "DOGE", 60),
        400
    );
    assert_eq!(
        create(&api, "user-3m", "hyperliquid_candles", "BTC", 3),
        400
    );
    assert_eq!(
        create(&api, "user-fund", "hyperliquid_funding", "BTC", 1440),
        400
    );
    let with_endpoint = request(
        &api,
        "POST",
        "/api/feeds",
        &json!({
            "id": "user-hl", "connector": "hyperliquid_candles", "instrument": "BTC",
            "interval_minutes": 60, "start": "2026-11-01", "endpoint": "https://example.com/info",
        }),
    );
    assert_eq!(with_endpoint.0, 400);
    assert!(
        Registry::parse(
            r#"[[feeds]]
id = "hl"
source = "hyperliquid-info"
venue = "hyperliquid"
instrument = "BTC"
dataset = "candles"
interval_minutes = 60
timezone = "UTC"
start = "2026-01-01"
archive = "hl.json"
format = "timestamp_rows"
fetcher = "hyperliquid_candles"
"#
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn daily_candles_archive_the_snapshot_and_cover_closed_days() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    assert_eq!(
        create(&api, "user-hl-btc-1d", "hyperliquid_candles", "BTC", 1440),
        201
    );
    let sync = request(
        &api,
        "POST",
        "/api/feeds/user-hl-btc-1d/sync",
        &json!({"period": "2026-12-01..2026-12-02"}),
    );
    assert_eq!(sync.0, 202);
    let calls = replay(&api, DAILY, |sent| {
        assert_eq!(
            sent,
            &json!({"type": "candleSnapshot", "req": {
                "coin": "BTC", "interval": "1d", "startTime": DECEMBER_FIRST_MS,
                "endTime": DECEMBER_FIRST_MS + 2 * 86_400_000 - 1,
            }})
        );
    })?;
    assert_eq!(calls.get(), 1);
    let (_, detail) = request(
        &api,
        "GET",
        "/api/feeds/user-hl-btc-1d?period=2026-12-01..2026-12-02",
        &Value::Null,
    );
    assert_eq!(detail["covered_count"], 2);
    assert_eq!(detail["expected_count"], 2);
    assert_eq!(detail["status"], "complete");
    assert_eq!(detail["source_rtt_ms"], 41);
    assert_eq!(detail["fetcher_capabilities"]["page_size"], 5000);
    let page = root.path().join(format!(
        "feeds/hyperliquid/user-hl-btc-1d/1/{DECEMBER_FIRST_MS}-{}",
        DECEMBER_FIRST_MS + 2 * 86_400_000
    ));
    assert_eq!(fs::read(page.join("response.json"))?, DAILY.as_bytes());
    let manifest: Value = serde_json::from_slice(&fs::read(page.join("manifest.json"))?)?;
    assert_eq!(manifest["status"], "validated");
    assert!(page.join("series.json").exists());
    Ok(())
}

#[test]
fn hourly_funding_covers_each_validated_hour() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    assert_eq!(
        create(
            &api,
            "user-hl-btc-funding",
            "hyperliquid_funding",
            "BTC",
            60
        ),
        201
    );
    let sync = request(
        &api,
        "POST",
        "/api/feeds/user-hl-btc-funding/sync",
        &json!({"period": "2026-12-01..2026-12-01"}),
    );
    assert_eq!(sync.0, 202);
    replay(&api, FUNDING, |sent| {
        assert_eq!(
            sent,
            &json!({"type": "fundingHistory", "coin": "BTC", "startTime": DECEMBER_FIRST_MS,
                "endTime": DECEMBER_FIRST_MS + 86_400_000 - 1})
        );
    })?;
    let (_, detail) = request(
        &api,
        "GET",
        "/api/feeds/user-hl-btc-funding?period=2026-12-01..2026-12-01",
        &Value::Null,
    );
    assert_eq!(detail["feed"]["dataset"], "funding");
    assert_eq!(detail["covered_count"], 24);
    assert_eq!(detail["status"], "complete");
    Ok(())
}

#[test]
fn malformed_rows_quarantine_the_page_without_coverage() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    assert_eq!(
        create(&api, "user-hl-bad", "hyperliquid_candles", "BTC", 1440),
        201
    );
    let period = json!({"period": "2026-12-01..2026-12-02"});
    assert_eq!(
        request(&api, "POST", "/api/feeds/user-hl-bad/sync", &period).0,
        202
    );
    let wrong_market: &'static str = DAILY.replacen(r#""s":"BTC""#, r#""s":"ETH""#, 1).leak();
    replay(&api, wrong_market, |_| {})?;
    let job = api.queue.list()?.pop().ok_or("missing job")?;
    assert_eq!(job.state, "failed");
    assert!(job.quarantined);
    assert!(api.queue.windows("user-hl-bad")?.is_empty());
    let manifest = root.path().join(format!(
        "feeds/hyperliquid/user-hl-bad/1/{DECEMBER_FIRST_MS}-{}/manifest.json",
        DECEMBER_FIRST_MS + 2 * 86_400_000
    ));
    let manifest: Value = serde_json::from_slice(&fs::read(manifest)?)?;
    assert_eq!(manifest["status"], "quarantined");

    assert_eq!(
        request(&api, "POST", "/api/feeds/user-hl-bad/sync", &period).0,
        202
    );
    let remote = Remote {
        hyperliquid: Box::new(|_| Err(CollectError::RateLimited)),
        subgraph: Box::new(|_, _| Err(std::io::Error::other("unexpected subgraph call").into())),
    };
    assert!(api.run_next_checked(
        |_| Err(CollectError::InvalidCoinbaseRequest),
        |_, _, _| Err("unexpected Binance call".into()),
        remote,
        || Ok(()),
    )?);
    let job = api
        .queue
        .list()?
        .into_iter()
        .find(|job| job.id == 2)
        .ok_or("missing job")?;
    assert_eq!(job.state, "failed");
    assert!(!job.quarantined);
    assert_eq!(
        job.error.as_deref(),
        Some(CollectError::RateLimited.to_string().as_str())
    );
    Ok(())
}

#[test]
fn sync_rejects_windows_outside_candle_retention_and_open_buckets() -> Result<()> {
    let root = tempfile::tempdir()?;
    let api = api(root.path())?;
    assert_eq!(
        create(&api, "user-hl-btc-1m", "hyperliquid_candles", "BTC", 1),
        201
    );
    let (code, body) = request(
        &api,
        "POST",
        "/api/feeds/user-hl-btc-1m/sync",
        &json!({"period": "2026-11-01..2026-11-07"}),
    );
    assert_eq!(code, 409);
    assert!(api.queue.list()?.is_empty());
    let day = body["error"]
        .as_str()
        .and_then(|text| text.rsplit_once("on or after "))
        .map(|(_, day)| day.to_owned())
        .ok_or("missing suggested day")?;
    let retry = request(
        &api,
        "POST",
        "/api/feeds/user-hl-btc-1m/sync",
        &json!({"period": format!("{day}..{day}")}),
    );
    assert_eq!(retry.0, 202);

    let now = crate::now_ms()?;
    let feed = Feed::managed(
        "user-hl".into(),
        "BTC".into(),
        60,
        "2026-01-01".into(),
        FetcherName::HyperliquidCandles,
    );
    let current = Period::containing(now / MINUTE_MS)?;
    let buckets = feed.expected_at(current, now)?;
    assert!(
        buckets
            .last()
            .is_some_and(|last| (last + 60) * MINUTE_MS <= now)
    );
    assert_eq!(first_retained_day(&feed, &buckets, now)?, None);
    Ok(())
}

#[test]
fn declarations_accept_only_supported_hyperliquid_shapes() {
    let feed = |fetcher, interval| {
        Feed::managed(
            "user-hl".into(),
            "BTC".into(),
            interval,
            "2026-01-01".into(),
            fetcher,
        )
    };
    assert!(declaration(&feed(FetcherName::HyperliquidCandles, 240)).is_ok());
    assert!(declaration(&feed(FetcherName::HyperliquidCandles, 3)).is_err());
    assert!(declaration(&feed(FetcherName::HyperliquidFunding, 1440)).is_err());
    assert!(declaration(&feed(FetcherName::CoinbaseCandles, 60)).is_err());
}
