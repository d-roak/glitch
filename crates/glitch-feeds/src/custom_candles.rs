use std::{fs, path::Path};

use glitch_num::Dec;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Period, Result,
    coverage::{DAY, Feed, date},
    freshness::{FetchedWindow, MINUTE_MS},
    queue::{Capabilities, Fetcher, LiveCapability, Work},
};

mod rest;
pub(crate) const REST_MAX_PAGES: u16 = rest::MAX_PAGES as u16;
pub(crate) use rest::RestSettings;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoolResponse {
    data: PoolData,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PoolData {
    pool_day_datas: Vec<PoolDay>,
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

#[derive(Serialize)]
pub(crate) struct Candle {
    start_ms: i64,
    end_ms: i64,
    open: String,
    high: String,
    low: String,
    close: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume_usd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume: Option<String>,
}

const POOL_QUERY: &str = "query PoolDays($pool: String!, $start: Int!, $end: Int!) {
    poolDayDatas(first: 31, orderBy: date, orderDirection: asc,
        where: {pool: $pool, date_gte: $start, date_lt: $end}) {
        date pool { id } open high low close volumeUSD
    }
}";

fn pool_request(pool: &str, start: i64, end: i64) -> Value {
    json!({"query": POOL_QUERY, "variables": {"pool": pool, "start": start * 60, "end": end * 60}})
}

fn mock_pool_response(request: &Value) -> Result<Vec<u8>> {
    let pool = request
        .pointer("/variables/pool")
        .and_then(Value::as_str)
        .ok_or("missing pool variable")?;
    let start = request
        .pointer("/variables/start")
        .and_then(Value::as_i64)
        .ok_or("missing start variable")?
        / 60;
    let end = request
        .pointer("/variables/end")
        .and_then(Value::as_i64)
        .ok_or("missing end variable")?
        / 60;
    pool_payload(pool, start, end)
}

fn pool_payload(pool: &str, start: i64, end: i64) -> Result<Vec<u8>> {
    let rows: Vec<_> = (start..end)
        .step_by(DAY as usize)
        .map(|minute| {
            json!({
                "date": minute * 60, "pool": {"id": pool},
                "open": "100", "high": "102", "low": "99", "close": "101", "volumeUSD": "404",
            })
        })
        .collect();
    Ok(serde_json::to_vec(&json!({"data":{"poolDayDatas":rows}}))?)
}

#[derive(Clone, Copy)]
pub(crate) enum WireFormat {
    Uniswap,
    Rest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestResponse {
    symbol: String,
    interval_minutes: i64,
    candles: Vec<RestCandle>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestCandle {
    start_ms: i64,
    open: String,
    high: String,
    low: String,
    close: String,
    volume: String,
}

fn rest_payload(instrument: &str, interval: i64, start: i64, end: i64) -> Result<Value> {
    let rows: Vec<_> = (start..end)
        .step_by(usize::try_from(interval)?)
        .map(|minute| {
            let time = minute * MINUTE_MS;
            let [open, high, low, close] = if interval == 60 {
                glitch_collect::mock_candles::prices(time.unsigned_abs(), 3_600_000)
            } else {
                [100, 102, 99, 101]
            };
            json!({
                "start_ms": time, "open": (open + 100).to_string(),
                "high": (high + 100).to_string(), "low": (low + 100).to_string(),
                "close": (close + 100).to_string(), "volume": "50",
            })
        })
        .collect();
    Ok(json!({
        "symbol": instrument, "interval_minutes": interval, "candles": rows,
    }))
}

impl WireFormat {
    fn payload(self, instrument: &str, interval: i64, start: i64, end: i64) -> Result<Vec<u8>> {
        match self {
            Self::Uniswap => {
                let request = pool_request(instrument, start, end);
                mock_pool_response(&request)
            }
            Self::Rest => Ok(serde_json::to_vec(&rest_payload(
                instrument, interval, start, end,
            )?)?),
        }
    }

    fn rows(
        self,
        bytes: &[u8],
        instrument: &str,
        interval: i64,
        start: i64,
        end: i64,
    ) -> Result<Vec<Candle>> {
        let start_ms = start * MINUTE_MS;
        let end_ms = end * MINUTE_MS;
        let step_ms = interval * MINUTE_MS;
        let rows = match self {
            Self::Uniswap => {
                let response: PoolResponse = serde_json::from_slice(bytes)?;
                response
                    .data
                    .pool_day_datas
                    .into_iter()
                    .map(|row| {
                        if row.pool.id != instrument {
                            return Err("unexpected pool identifier".into());
                        }
                        Ok(Candle {
                            start_ms: row
                                .date
                                .checked_mul(1000)
                                .ok_or("pool timestamp overflow")?,
                            end_ms: 0,
                            open: row.open,
                            high: row.high,
                            low: row.low,
                            close: row.close,
                            volume_usd: Some(row.volume_usd),
                            volume: None,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?
            }
            Self::Rest => {
                let response: RestResponse = serde_json::from_slice(bytes)?;
                if response.symbol != instrument || response.interval_minutes != interval {
                    return Err("unexpected REST candle symbol or interval".into());
                }
                response
                    .candles
                    .into_iter()
                    .map(|row| Candle {
                        start_ms: row.start_ms,
                        end_ms: 0,
                        open: row.open,
                        high: row.high,
                        low: row.low,
                        close: row.close,
                        volume_usd: None,
                        volume: Some(row.volume),
                    })
                    .collect()
            }
        };
        validate(rows, start_ms, end_ms, step_ms)
    }
}

pub(crate) trait Connector {
    fn directory(&self) -> &'static str;
    fn mock_bytes(
        &self,
        endpoint: Option<&str>,
        settings: Option<&RestSettings>,
        instrument: &str,
        interval: i64,
        window: std::ops::Range<i64>,
    ) -> Result<Vec<u8>>;
    fn parse(
        &self,
        bytes: &[u8],
        settings: Option<&RestSettings>,
        instrument: &str,
        interval: i64,
        window: std::ops::Range<i64>,
    ) -> Result<Vec<Candle>>;

    fn sample(
        &self,
        endpoint: Option<&str>,
        settings: Option<&RestSettings>,
        instrument: &str,
        interval: i64,
        start: i64,
    ) -> Result<Value> {
        let end = start + interval;
        let bytes = self.mock_bytes(endpoint, settings, instrument, interval, start..end)?;
        Ok(serde_json::to_value(self.parse(
            &bytes,
            settings,
            instrument,
            interval,
            start..end,
        )?)?)
    }
}

impl Connector for WireFormat {
    fn directory(&self) -> &'static str {
        match self {
            Self::Uniswap => "feeds/uniswap",
            Self::Rest => "feeds/rest",
        }
    }

    fn mock_bytes(
        &self,
        endpoint: Option<&str>,
        settings: Option<&RestSettings>,
        instrument: &str,
        interval: i64,
        window: std::ops::Range<i64>,
    ) -> Result<Vec<u8>> {
        match settings {
            Some(settings) => Ok(serde_json::to_vec(&settings.mock_pages(
                endpoint.ok_or("missing REST endpoint")?,
                instrument,
                interval,
                window.start,
                window.end,
            )?)?),
            None => self.payload(instrument, interval, window.start, window.end),
        }
    }

    fn parse(
        &self,
        bytes: &[u8],
        settings: Option<&RestSettings>,
        instrument: &str,
        interval: i64,
        window: std::ops::Range<i64>,
    ) -> Result<Vec<Candle>> {
        match settings {
            Some(settings) => validate(
                settings.rows(bytes)?,
                window.start * MINUTE_MS,
                window.end * MINUTE_MS,
                interval * MINUTE_MS,
            ),
            None => self.rows(bytes, instrument, interval, window.start, window.end),
        }
    }
}

fn validate(rows: Vec<Candle>, start_ms: i64, end_ms: i64, step_ms: i64) -> Result<Vec<Candle>> {
    let mut previous = None;
    rows.into_iter()
        .map(|mut row| {
            if row.start_ms % step_ms != 0
                || !(start_ms..end_ms).contains(&row.start_ms)
                || previous.is_some_and(|last| row.start_ms <= last)
            {
                return Err("unexpected candle timestamp or row order".into());
            }
            previous = Some(row.start_ms);
            let open = Dec::parse(&row.open)?;
            let high = Dec::parse(&row.high)?;
            let low = Dec::parse(&row.low)?;
            let close = Dec::parse(&row.close)?;
            let volume = Dec::parse(
                row.volume_usd
                    .as_deref()
                    .or(row.volume.as_deref())
                    .ok_or("missing candle volume")?,
            )?;
            let zero = Dec::parse("0")?;
            if !low.compare(&zero).is_gt()
                || volume.compare(&zero).is_lt()
                || [open, close]
                    .iter()
                    .any(|price| price.compare(&low).is_lt() || price.compare(&high).is_gt())
            {
                return Err("invalid candle prices or volume".into());
            }
            row.end_ms = row.start_ms + step_ms;
            Ok(row)
        })
        .collect()
}

pub(crate) fn capabilities(feed: &Feed) -> Capabilities {
    let (page_size, request_budget) = match feed.rest_settings.as_ref() {
        Some(settings) if settings.offset() => {
            (Some(rest::PAGE_SIZE as u64), rest::MAX_PAGES as u64)
        }
        Some(_) => (None, 1),
        None => (Some(31), 1),
    };
    Capabilities {
        live: LiveCapability::None,
        poll_offset_ms: None,
        history_start: Some(feed.start.clone()),
        page_size,
        request_budget: Some(request_budget),
        empty_windows: false,
    }
}

pub(crate) struct CustomCandles<'a> {
    pub connector: &'a dyn Connector,
    pub feed: &'a Feed,
    pub root: &'a Path,
    pub period: Period,
    pub min_free_bytes: u64,
}

impl Fetcher for CustomCandles<'_> {
    fn run(&mut self, work: Work<'_>) -> Result<()> {
        use std::io::Write;

        (work.check_cancel)()?;
        let start = self.period.bounds().0.max(date(&self.feed.start)?);
        let interval = self.feed.interval_minutes;
        let end = start + work.job.buckets_total * interval;
        let instrument = self.feed.instrument.as_str();
        let directory = self
            .root
            .join(self.connector.directory())
            .join(&self.feed.id);
        crate::coinbase::disk_guard(self.root, self.min_free_bytes)?;
        fs::create_dir_all(&directory)?;
        let lock = fs::File::open(&directory)?;
        lock.try_lock()?;
        let archive = directory.join(format!("{start}-{end}.json"));
        let (bytes, publish) = match fs::read(&archive) {
            Ok(bytes) => (bytes, false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (
                self.connector.mock_bytes(
                    self.feed.endpoint.as_deref(),
                    self.feed.rest_settings.as_ref(),
                    instrument,
                    interval,
                    start..end,
                )?,
                true,
            ),
            Err(error) => return Err(error.into()),
        };
        let rows = self.connector.parse(
            &bytes,
            self.feed.rest_settings.as_ref(),
            instrument,
            interval,
            start..end,
        )?;
        if publish {
            let total =
                crate::coinbase::archive_bytes(&directory)?.saturating_add(bytes.len() as u64);
            if total
                > self
                    .feed
                    .byte_budget
                    .ok_or("missing candle archive budget")?
            {
                return Err("candle archive exceeds the feed byte budget".into());
            }
            let mut file = tempfile::NamedTempFile::new_in(&directory)?;
            file.write_all(&bytes)?;
            file.as_file().sync_all()?;
            file.persist_noclobber(archive)?;
            lock.sync_all()?;
        }
        for (index, row) in rows.into_iter().enumerate() {
            (work.check_cancel)()?;
            (work.record_window)(FetchedWindow {
                start: row.start_ms / MINUTE_MS,
                end: row.end_ms / MINUTE_MS,
                retrieved_at_ms: end * MINUTE_MS + 1000,
                source_rtt_ms: 10,
                last_candle_end_ms: Some(row.end_ms),
            })?;
            (work.progress)(i64::try_from(index + 1)?)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "custom_candles_test.rs"]
mod tests;
