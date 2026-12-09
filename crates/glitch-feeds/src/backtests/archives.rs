use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Archive, HOUR_MS, Work};
use crate::{
    Result,
    coverage::{AssetClass, Feed, FetcherName, date_label},
    freshness::MINUTE_MS,
    http::{Api, Response},
};

const HOUR: i64 = 60;
const DEFAULT_HOURS: i64 = 48;
const MAX_PAGE_BYTES: u64 = 4 * 1024 * 1024;

pub(super) fn select(feed: &Feed, mock: bool) -> Option<Archive> {
    let path = if mock {
        if feed.interval_minutes != HOUR {
            return None;
        }
        let directory = match feed.fetcher? {
            FetcherName::MockHyperliquid => "hyperliquid",
            FetcherName::CoinbaseCandles => "coinbase",
            FetcherName::BinanceKlines => "binance",
            FetcherName::BinanceUsdMKlines => "binance-usd-m",
            FetcherName::RestCandles => "rest",
            _ => return None,
        };
        Path::new("feeds").join(directory).join(&feed.id)
    } else {
        feed.hourly_backtest_archive()?.to_owned()
    };
    Some(Archive {
        path,
        instrument: feed.instrument.clone(),
        mock,
    })
}

fn ranges(spans: impl IntoIterator<Item = (i64, i64)>) -> Vec<(i64, i64)> {
    let mut spans: Vec<_> = spans.into_iter().collect();
    spans.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (start, end) in spans {
        if let Some((_, previous_end)) = merged.last_mut()
            && start <= *previous_end
        {
            *previous_end = (*previous_end).max(end);
        } else {
            merged.push((start, end));
        }
    }
    merged.retain(|(start, end)| end - start >= 2 * HOUR);
    merged
}

#[derive(Serialize)]
struct CatalogEntry<'a> {
    id: &'a str,
    #[serde(rename = "class")]
    asset_class: AssetClass,
    ranges: Vec<[i64; 2]>,
    start: i64,
    end: i64,
}

pub(crate) fn catalog(api: &Api) -> Result<Response> {
    let users = if api.mock {
        api.queue.user_feeds()?
    } else {
        Vec::new()
    };
    let mut archives = Vec::new();
    let catalog = api.queue.dataset_catalog()?;
    for feed in api.registry.0.values().chain(
        users
            .iter()
            .filter(|user| user.enabled)
            .map(|user| &user.feed),
    ) {
        if catalog.get(&feed.id).is_some_and(|entry| entry.hidden)
            || select(feed, api.mock).is_none()
        {
            continue;
        }
        let coverage = if api.mock {
            ranges(
                api.queue
                    .windows(&feed.id)?
                    .into_iter()
                    .filter_map(|window| {
                        // A successfully retrieved empty page has no replayable candles.
                        (window.last_candle_end_ms? > 0).then_some((window.start, window.end))
                    }),
            )
        } else {
            let Ok(evidence) = feed.read(&api.root) else {
                continue;
            };
            ranges(
                evidence
                    .buckets
                    .into_iter()
                    .map(|minute| (minute, minute + HOUR)),
            )
        };
        let Some(&(start, end)) = coverage
            .iter()
            .rev()
            .find(|(start, end)| end - start >= DEFAULT_HOURS * HOUR)
            .or_else(|| coverage.iter().max_by_key(|(start, end)| end - start))
        else {
            continue;
        };
        archives.push(CatalogEntry {
            id: &feed.id,
            asset_class: feed.asset_class,
            ranges: coverage
                .into_iter()
                .map(|(start, end)| [start * MINUTE_MS, end * MINUTE_MS])
                .collect(),
            start: start.max(end - DEFAULT_HOURS * HOUR) * MINUTE_MS,
            end: end * MINUTE_MS,
        });
    }
    archives.sort_by(|a, b| {
        // Prefer a complete warm-up with recent data, then sort by stable dataset ID.
        let key = |entry: &CatalogEntry<'_>| {
            (
                entry.end - entry.start == DEFAULT_HOURS * HOUR_MS,
                entry.end,
            )
        };
        key(b).cmp(&key(a)).then_with(|| a.id.cmp(b.id))
    });
    Ok((200, json!({"archives": archives, "mock": api.mock})))
}

#[derive(Deserialize)]
struct Candle {
    #[serde(alias = "t", alias = "open_utc_ms")]
    start_ms: i64,
    #[serde(alias = "T", alias = "available_utc_ms")]
    end_ms: i64,
    #[serde(alias = "o")]
    open: String,
    #[serde(alias = "h")]
    high: String,
    #[serde(alias = "l")]
    low: String,
    #[serde(alias = "c")]
    close: String,
}

type Bar = (i64, String, String, String, String);

fn read(root: &Path, path: &Path) -> Result<Vec<u8>> {
    let path = root.join(path).canonicalize()?;
    if !path.starts_with(root) || !path.is_file() {
        return Err("invalid mock candle page path".into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_PAGE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err("mock candle page exceeds its size limit".into());
    }
    Ok(bytes)
}

fn page_path(
    directory: &Path,
    provider: &str,
    instrument: &str,
    job: i64,
    start: i64,
    end: i64,
) -> Result<PathBuf> {
    Ok(match provider {
        "hyperliquid" => directory
            .join(job.to_string())
            .join(start.to_string())
            .join("response.json"),
        "coinbase" => directory.join(format!(
            "{instrument}-3600-{}-{}.json",
            start * 60,
            end * 60
        )),
        "binance" | "binance-usd-m" => {
            let prefix = if provider == "binance" {
                ""
            } else {
                "usd-m-klines-"
            };
            directory.join(format!(
                "{prefix}{instrument}-1h-{}.provenance.json",
                date_label(start)?
            ))
        }
        "rest" => directory.join(format!("{start}-{end}.json")),
        _ => return Err("unknown mock candle provider".into()),
    })
}

fn read_page(root: &Path, path: &Path, provider: &str, instrument: &str) -> Result<Vec<Candle>> {
    let bytes = read(root, path)?;
    let mut data: Value = serde_json::from_slice(&bytes)?;
    if provider == "hyperliquid" {
        let manifest: Value =
            serde_json::from_slice(&read(root, &path.with_file_name("manifest.json"))?)?;
        let hash = glitch_canon::sha256_hex(&bytes);
        if manifest.get("status").and_then(Value::as_str) != Some("validated")
            || manifest.get("response_sha256").and_then(Value::as_str) != Some(&hash)
            || !data.as_array().is_some_and(|rows| {
                rows.iter().all(|row| {
                    row.get("s").and_then(Value::as_str) == Some(instrument)
                        && row.get("i").and_then(Value::as_str) == Some("1h")
                })
            })
        {
            return Err("invalid mock Hyperliquid candle manifest or instrument".into());
        }
        return Ok(serde_json::from_value(data)?);
    }
    let text = |key| data.get(key).and_then(Value::as_str);
    let integer = |key| data.get(key).and_then(Value::as_i64);
    let valid = match provider {
        "coinbase" => text("product") == Some(instrument) && integer("granularity") == Some(3600),
        "binance" | "binance-usd-m" => {
            text("symbol") == Some(instrument) && text("interval") == Some("1h")
        }
        "rest" => text("symbol") == Some(instrument) && integer("interval_minutes") == Some(HOUR),
        _ => false,
    };
    if !valid {
        return Err("mock hourly archive identity mismatch".into());
    }
    let mut rows = data
        .get_mut("candles")
        .ok_or("missing archive candles")?
        .take();
    if provider == "rest" {
        for row in rows.as_array_mut().ok_or("invalid REST candles")? {
            let end = row
                .get("start_ms")
                .and_then(Value::as_i64)
                .and_then(|start| start.checked_add(HOUR_MS))
                .ok_or("invalid REST candle timestamp")?;
            drop(
                row.as_object_mut()
                    .ok_or("invalid REST candle")?
                    .insert("end_ms".into(), json!(end)),
            );
        }
    }
    Ok(serde_json::from_value(rows)?)
}

/// Read the same captured pages represented by the Archive coverage ledger.
/// Keep the first published candle on overlapping syncs and reject missing hours.
pub(crate) fn mock_bars(work: &Work<'_>) -> Result<Vec<Bar>> {
    let mut parts = work.archive.path.iter();
    if parts.next().and_then(|part| part.to_str()) != Some("feeds") {
        return Err("invalid mock archive directory".into());
    }
    let provider = parts
        .next()
        .and_then(|part| part.to_str())
        .ok_or("missing mock provider")?;
    let root = work.archive_root.canonicalize()?;
    let start = work.request.start / MINUTE_MS;
    let end = work.request.end / MINUTE_MS;
    let windows = {
        let db = work.queue.db()?;
        let mut query = db.prepare(
            "SELECT j.id, w.start_minute, w.end_minute, j.buckets_total
             FROM fetched_windows w JOIN feed_jobs j ON j.id=w.job_id
             WHERE j.feed=?1 AND w.start_minute < ?3 AND w.end_minute > ?2
               AND w.last_candle_end_ms > 0 ORDER BY w.id",
        )?;
        query
            .query_map(params![work.request.feed_id, start, end], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let coverage: BTreeSet<_> = windows
        .iter()
        .flat_map(|&(_, from, to, _)| (from.max(start)..to.min(end)).step_by(HOUR as usize))
        .collect();
    let mut seen = BTreeSet::new();
    let mut rest_jobs = BTreeSet::new();
    let mut bars = BTreeMap::new();
    for (job, window_start, window_end, count) in windows {
        if (work.check_cancel)()? {
            return Err("backtest cancelled".into());
        }
        let (page_start, page_end) = if provider == "rest" {
            // REST publishes one archive per sync, with one ledger row per candle.
            if !rest_jobs.insert(job) {
                continue;
            }
            let first: i64 = work.queue.db()?.query_row(
                "SELECT min(start_minute) FROM fetched_windows WHERE job_id=?1",
                [job],
                |row| row.get(0),
            )?;
            (first, first + count * HOUR)
        } else {
            (window_start, window_end)
        };
        let path = page_path(
            &work.archive.path,
            provider,
            &work.archive.instrument,
            job,
            page_start,
            page_end,
        )?;
        if !seen.insert(path.clone()) {
            continue;
        }
        let rows = read_page(&root, &path, provider, &work.archive.instrument)?;
        let mut previous = None;
        for row in rows {
            let minute = row.start_ms / MINUTE_MS;
            let correction = i64::from(provider == "hyperliquid");
            if row.start_ms % HOUR_MS != 0
                || row.start_ms.checked_add(HOUR_MS - correction) != Some(row.end_ms)
                || previous.is_some_and(|last| last >= minute)
            {
                return Err("mock hourly archive has duplicate or invalid candle bounds".into());
            }
            previous = Some(minute);
            if coverage.contains(&minute) {
                bars.entry(minute).or_insert((
                    row.start_ms,
                    row.open,
                    row.high,
                    row.low,
                    row.close,
                ));
            }
        }
    }
    (start..end)
        .step_by(HOUR as usize)
        .map(|minute| {
            if let Some(bar) = bars.remove(&minute) {
                return Ok(bar);
            }
            let day = date_label(minute)?;
            let hour = minute / HOUR % 24;
            Err(format!("Hourly archive has a coverage gap at {day} {hour:02}:00 UTC").into())
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use rusqlite::Connection;

    use super::*;
    use crate::{Period, backtests::Request, coverage::Registry, queue::Queue};

    #[test]
    fn catalog_and_replay_use_published_mock_pages_and_preserve_gaps() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut registry = Registry::parse(include_str!("../../../../config/data-feeds.toml"))?;
        registry.0.values_mut().for_each(Feed::enable_mock);
        let api = Api {
            registry,
            queue: Queue::new(Connection::open_in_memory()?)?,
            root: root.path().into(),
            min_free_bytes: 0,
            markets: None,
            live_sources: None,
            news: None,
            mock: true,
        };
        let binance = crate::user_feeds::connectors(true);
        let terms = binance["connectors"]
            .as_array()
            .ok_or("missing connectors")?
            .iter()
            .find(|row| row["kind"] == "binance_klines")
            .ok_or("missing Binance")?["terms_notice"]["version"]
            .clone();
        for input in [
            json!({"id":"user-spot-test", "connector":"binance_klines", "instrument":"ETHUSDT",
                "interval_minutes":60, "start":"2025-01-30", "terms_acceptance":terms}),
            json!({"id":"user-usdm-test", "connector":"binance_usd_m_klines", "instrument":"SOLUSDT",
                "interval_minutes":60, "start":"2025-01-30", "terms_acceptance":terms}),
            json!({"id":"user-rest-test", "connector":"rest_candles", "instrument":"BTC-USD",
                "interval_minutes":60, "start":"2025-01-30", "endpoint":"https://example.com/candles"}),
        ] {
            let body = input.to_string();
            let header = format!(
                "POST /api/feeds HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nContent-Type: application/json\r\nContent-Length: {}",
                body.len()
            );
            let (code, response) = api.respond(&header, body.as_bytes(), "localhost");
            assert_eq!(code, 201, "{response}");
        }
        let period = Period::parse("2025-01")?;
        for id in [
            "cb-btc-1h",
            "user-spot-test",
            "user-usdm-test",
            "user-rest-test",
        ] {
            let hours = if id == "cb-btc-1h" { 31 * 24 } else { 48 };
            api.queue.enqueue(id, period, hours)?;
            assert!(api.run_next()?);
        }
        let march = Period::parse("2026-03")?;
        api.queue.enqueue("hl-btc-1h", march, 31 * 24)?;
        assert!(api.run_next()?);

        let (_, catalog) = catalog(&api)?;
        let archives = catalog["archives"].as_array().ok_or("missing archives")?;
        for id in [
            "cb-btc-1h",
            "user-spot-test",
            "user-usdm-test",
            "user-rest-test",
            "hl-btc-1h",
        ] {
            let entry = archives
                .iter()
                .find(|entry| entry["id"] == id)
                .ok_or("hourly dataset missing from catalog")?;
            assert_eq!(entry["class"], "crypto");
            let start = entry["start"].as_i64().ok_or("missing start")?;
            let end = entry["end"].as_i64().ok_or("missing end")?;
            let archive = super::super::ArchiveSelector::select(&api, id)?
                .ok_or("archive selection failed")?;
            let mut work = Work {
                archive_root: &api.root,
                queue: &api.queue,
                archive,
                source: String::new(),
                request: Request {
                    version: String::new(),
                    feed_id: id.into(),
                    start,
                    end,
                    fee_bps: 0.into(),
                    params: Value::Null,
                },
                check_cancel: &|| Ok(false),
            };
            let bars = mock_bars(&work)?;
            assert_eq!(bars.len(), 48);
            assert_eq!(bars.first().map(|bar| bar.0), Some(start));
            let (open, high, low, close) = {
                let [open, high, low, close] =
                    glitch_collect::mock_candles::prices(start.unsigned_abs(), HOUR_MS as u64);
                let offset = if id == "user-rest-test" { 100 } else { 0 };
                (open + offset, high + offset, low + offset, close + offset)
            };
            assert_eq!(
                bars.first(),
                Some(&(
                    start,
                    open.to_string(),
                    high.to_string(),
                    low.to_string(),
                    close.to_string()
                ))
            );
            if id == "hl-btc-1h" {
                assert!(
                    entry["ranges"]
                        .as_array()
                        .is_some_and(|ranges| ranges.len() > 1)
                );
                work.request.start = (march.bounds().0 + 3 * 1440 - 60) * MINUTE_MS;
                work.request.end = work.request.start + 2 * HOUR_MS;
                let failure = mock_bars(&work)
                    .err()
                    .ok_or("missing day must fail the backtest")?;
                assert_eq!(
                    failure.to_string(),
                    "Hourly archive has a coverage gap at 2026-03-04 00:00 UTC"
                );
            }
        }
        Ok(())
    }
}
