use std::{fs, io::Write, path::Path, time::Instant};

use glitch_collect::Error as CollectError;
use glitch_num::Dec;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::{
    Period, Result,
    coinbase::disk_guard,
    coverage::{DAY, Feed, date},
    freshness::{FetchedWindow, MINUTE_MS},
    hyperliquid::tree_bytes,
    queue::{Capabilities, Fetcher, LiveCapability, Work},
    user_feeds::valid_subgraph_endpoint,
};

pub(crate) const REQUEST_BUDGET: u16 = 1;
const PAGE_DAYS: i64 = 31;
const DAY_SECONDS: i64 = DAY * 60;
const QUERY: &str = "query PoolDays($pool: String!, $start: Int!, $end: Int!) { _meta { block { number timestamp } } poolDayDatas(first: 31, orderBy: date, orderDirection: asc, where: {pool: $pool, date_gte: $start, date_lt: $end}) { date pool { id } open high low close volumeUSD } }";

#[derive(Debug, thiserror::Error)]
#[error("Uniswap v3 subgraph response was quarantined: {0}")]
pub(crate) struct Quarantine(String);

fn quarantine(reason: impl Into<String>) -> Quarantine {
    Quarantine(reason.into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    data: Data,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Data {
    #[serde(rename = "_meta")]
    meta: Meta,
    pool_day_datas: Vec<PoolDay>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Meta {
    block: Block,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block {
    number: u64,
    timestamp: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoolDay {
    date: i64,
    pool: Pool,
    open: String,
    high: String,
    low: String,
    close: String,
    #[serde(rename = "volumeUSD")]
    volume_usd: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pool {
    id: String,
}

pub(crate) fn capabilities(feed: &Feed) -> Capabilities {
    Capabilities {
        live: LiveCapability::None,
        poll_offset_ms: None,
        history_start: Some(feed.start.clone()),
        page_size: Some(PAGE_DAYS as u64),
        request_budget: Some(u64::from(REQUEST_BUDGET)),
        empty_windows: true,
    }
}

pub(crate) fn request(pool: &str, start_minute: i64, end_minute: i64) -> Result<Vec<u8>> {
    if start_minute % DAY != 0
        || end_minute % DAY != 0
        || start_minute >= end_minute
        || end_minute - start_minute > PAGE_DAYS * DAY
    {
        return Err("Uniswap v3 requests cover 1 to 31 whole UTC days".into());
    }
    Ok(serde_json::to_vec(&json!({
        "query": QUERY,
        "variables": {"pool": pool, "start": start_minute * 60, "end": end_minute * 60},
    }))?)
}

fn decimal(text: &str) -> Option<Dec> {
    let (whole, fractional) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || whole.len() > 40
        || fractional.len() > 40
        || text.ends_with('.')
        || !whole
            .bytes()
            .chain(fractional.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Dec::parse(text).ok()
}

fn rate_limited(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
        value
            .pointer("/errors/0/extensions/code")
            .and_then(Value::as_str)
            == Some("RATE_LIMITED")
    })
}

pub(crate) fn parse(
    bytes: &[u8],
    pool: &str,
    start_minute: i64,
    end_minute: i64,
) -> std::result::Result<Vec<i64>, Quarantine> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| quarantine("response is not JSON"))?;
    if let Some(errors) = value.get("errors") {
        let message = errors
            .pointer("/0/message")
            .and_then(Value::as_str)
            .unwrap_or("unreadable GraphQL error");
        let message: String = message
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        return Err(quarantine(format!("subgraph returned an error: {message}")));
    }
    let response: Response = serde_json::from_value(value)
        .map_err(|error| quarantine(format!("unexpected response shape: {error}")))?;
    let indexed = response
        .data
        .meta
        .block
        .timestamp
        .ok_or_else(|| quarantine("subgraph did not report its indexed block timestamp"))?;
    if indexed < end_minute * 60 {
        return Err(quarantine(format!(
            "subgraph has indexed only through block {} at {indexed}s, before the requested window ends",
            response.data.meta.block.number
        )));
    }
    let zero = Dec::parse("0").map_err(|_| quarantine("invalid zero"))?;
    let mut previous = None;
    response
        .data
        .pool_day_datas
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let reject = |reason: &str| quarantine(format!("pool day {index}: {reason}"));
            if row.pool.id != pool {
                return Err(reject("unexpected pool identifier"));
            }
            if row.date % DAY_SECONDS != 0
                || !(start_minute * 60..end_minute * 60).contains(&row.date)
                || previous.is_some_and(|last| row.date <= last)
            {
                return Err(reject("unexpected date or row order"));
            }
            previous = Some(row.date);
            let parse = |text: &str| decimal(text).ok_or_else(|| reject("malformed decimal"));
            let [open, high, low, close] =
                [&row.open, &row.high, &row.low, &row.close].map(|text| parse(text));
            let (open, high, low, close) = (open?, high?, low?, close?);
            parse(&row.volume_usd)?;
            if !low.compare(&zero).is_gt()
                || [open, close]
                    .iter()
                    .any(|price| price.compare(&low).is_lt() || price.compare(&high).is_gt())
            {
                return Err(reject("prices are not a valid OHLC bar"));
            }
            Ok(row.date / 60)
        })
        .collect()
}

pub(crate) struct Uniswap<'a, F> {
    pub feed: &'a Feed,
    pub root: &'a Path,
    pub period: Period,
    pub min_free_bytes: u64,
    pub post: F,
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

impl<F> Fetcher for Uniswap<'_, F>
where
    F: FnMut(&Url, Vec<u8>) -> std::result::Result<Vec<u8>, CollectError>,
{
    fn run(&mut self, work: Work<'_>) -> Result<()> {
        if work.job.buckets_total <= 0 {
            return Err("period has no completed UTC days within the feed history".into());
        }
        let endpoint = self
            .feed
            .endpoint
            .as_deref()
            .filter(|endpoint| valid_subgraph_endpoint(endpoint))
            .ok_or("Uniswap v3 feed has no valid subgraph endpoint")?;
        let url = Url::parse(endpoint)?;
        let pool = self.feed.instrument.as_str();
        let start = self.period.bounds().0.max(date(&self.feed.start)?);
        let end = start + work.job.buckets_total * self.feed.interval_minutes;
        let body = request(pool, start, end)?;
        let feed_directory = self.root.join("feeds/uniswap").join(&self.feed.id);
        let directory = feed_directory.join(work.job.id.to_string());
        disk_guard(self.root, self.min_free_bytes)?;
        fs::create_dir_all(&directory)?;
        let guard = fs::File::open(&feed_directory)?;
        guard.try_lock()?;
        let budget = self
            .feed
            .byte_budget
            .ok_or("missing Uniswap byte budget")?
            .checked_sub(tree_bytes(&feed_directory)?)
            .ok_or("Uniswap archive exceeds the feed byte budget")?;
        (work.check_cancel)()?;
        let started = Instant::now();
        let response = (self.post)(&url, body.clone())?;
        let retrieved_at_ms = crate::now_ms()?;
        let round_trip_ms = i64::try_from(started.elapsed().as_millis())?;
        if rate_limited(&response) {
            return Err(CollectError::RateLimited.into());
        }
        let result = parse(&response, pool, start, end);
        let staging = tempfile::tempdir_in(&directory)?;
        write(&staging.path().join("request.json"), &body)?;
        write(&staging.path().join("response.json"), &response)?;
        write(
            &staging.path().join("manifest.json"),
            &serde_json::to_vec_pretty(&json!({
                "schema_version": 1,
                "endpoint": endpoint,
                "pool": pool,
                "window": {"start_ms": start * MINUTE_MS, "end_ms": end * MINUTE_MS},
                "retrieved_at_ms": retrieved_at_ms,
                "round_trip_ms": round_trip_ms,
                "request_sha256": glitch_canon::sha256_hex(&body),
                "response_sha256": glitch_canon::sha256_hex(&response),
                "pool_days": result.as_ref().ok().map(Vec::len),
                "status": if result.is_ok() { "validated" } else { "quarantined" },
                "error": result.as_ref().err().map(ToString::to_string),
            }))?,
        )?;
        if tree_bytes(staging.path())? > budget {
            return Err("Uniswap archive exceeds the feed byte budget".into());
        }
        fs::rename(
            staging.keep(),
            directory.join(format!("{}-{}", start * MINUTE_MS, end * MINUTE_MS)),
        )?;
        fs::File::open(&directory)?.sync_all()?;
        for day in result? {
            (work.check_cancel)()?;
            (work.record_window)(FetchedWindow {
                start: day,
                end: day + DAY,
                retrieved_at_ms,
                source_rtt_ms: round_trip_ms,
                last_candle_end_ms: Some((day + DAY) * MINUTE_MS),
            })?;
        }
        (work.progress)(work.job.buckets_total)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "uniswap_test.rs"]
mod tests;
