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
struct PoolCandle {
    start_ms: i64,
    end_ms: i64,
    open: String,
    high: String,
    low: String,
    close: String,
    volume_usd: String,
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

fn pool_rows(bytes: &[u8], pool: &str, start: i64, end: i64) -> Result<Vec<PoolCandle>> {
    let response: PoolResponse = serde_json::from_slice(bytes)?;
    let mut previous = None;
    response
        .data
        .pool_day_datas
        .into_iter()
        .map(|row| {
            let minute = row.date / 60;
            if row.pool.id != pool
                || row.date % (DAY * 60) != 0
                || !(start..end).contains(&minute)
                || previous.is_some_and(|last| minute <= last)
            {
                return Err("unexpected pool, timestamp or row order".into());
            }
            previous = Some(minute);
            let open = Dec::parse(&row.open)?;
            let high = Dec::parse(&row.high)?;
            let low = Dec::parse(&row.low)?;
            let close = Dec::parse(&row.close)?;
            let volume = Dec::parse(&row.volume_usd)?;
            let zero = Dec::parse("0")?;
            if !low.compare(&zero).is_gt()
                || volume.compare(&zero).is_lt()
                || [open, close]
                    .iter()
                    .any(|price| price.compare(&low).is_lt() || price.compare(&high).is_gt())
            {
                return Err("invalid pool candle prices or volume".into());
            }
            Ok(PoolCandle {
                start_ms: minute * MINUTE_MS,
                end_ms: (minute + DAY) * MINUTE_MS,
                open: row.open,
                high: row.high,
                low: row.low,
                close: row.close,
                volume_usd: row.volume_usd,
            })
        })
        .collect()
}

pub(crate) fn sample(pool: &str, start: i64) -> Result<Value> {
    let end = start + DAY;
    let bytes = pool_payload(pool, start, end)?;
    Ok(serde_json::to_value(pool_rows(&bytes, pool, start, end)?)?)
}

pub(crate) fn capabilities(feed: &Feed) -> Capabilities {
    Capabilities {
        live: LiveCapability::None,
        poll_offset_ms: None,
        history_start: Some(feed.start.clone()),
        page_size: Some(31),
        request_budget: Some(1),
        empty_windows: false,
    }
}

pub(crate) struct Uniswap<'a> {
    pub feed: &'a Feed,
    pub root: &'a Path,
    pub period: Period,
    pub min_free_bytes: u64,
}

impl Fetcher for Uniswap<'_> {
    fn run(&mut self, work: Work<'_>) -> Result<()> {
        use std::io::Write;

        (work.check_cancel)()?;
        let start = self.period.bounds().0.max(date(&self.feed.start)?);
        let end = start + work.job.buckets_total * DAY;
        let pool = self.feed.instrument.as_str();
        let directory = self.root.join("feeds/uniswap").join(&self.feed.id);
        crate::coinbase::disk_guard(self.root, self.min_free_bytes)?;
        fs::create_dir_all(&directory)?;
        let lock = fs::File::open(&directory)?;
        lock.try_lock()?;
        let archive = directory.join(format!("{start}-{end}.json"));
        let (bytes, publish) = match fs::read(&archive) {
            Ok(bytes) => (bytes, false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (pool_payload(pool, start, end)?, true)
            }
            Err(error) => return Err(error.into()),
        };
        let rows = pool_rows(&bytes, pool, start, end)?;
        if publish {
            let total =
                crate::coinbase::archive_bytes(&directory)?.saturating_add(bytes.len() as u64);
            if total > self.feed.byte_budget.ok_or("missing pool archive budget")? {
                return Err("pool archive exceeds the feed byte budget".into());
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
