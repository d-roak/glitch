use std::{fs, path::Path};

use glitch_collect::{
    Error as CollectError, InfoRequest, RawResponse,
    hyperliquid_history::{CaptureError, Feed as HistoryFeed, Interval, Plan, Window},
};

use crate::{
    Period, Result,
    coinbase::disk_guard,
    coverage::{DAY, Feed, FetcherName, date, date_label},
    freshness::{FetchedWindow, MINUTE_MS},
    queue::{Capabilities, Fetcher, LiveCapability, Work},
};

pub(crate) const REQUEST_BUDGET: u16 = 8;

pub(crate) fn declaration(feed: &Feed) -> Result<HistoryFeed<'_>> {
    match feed.fetcher {
        Some(FetcherName::HyperliquidCandles) => {
            let interval = Interval::from_minutes(u64::try_from(feed.interval_minutes)?)
                .ok_or("unsupported Hyperliquid candle interval")?;
            HistoryFeed::candles(&feed.instrument, interval)
                .map_err(|error| error.to_string().into())
        }
        Some(FetcherName::HyperliquidFunding) if feed.interval_minutes == 60 => {
            HistoryFeed::funding(&feed.instrument).map_err(|error| error.to_string().into())
        }
        _ => Err("expected a Hyperliquid candle or hourly funding feed".into()),
    }
}

pub(crate) fn capabilities(feed: &Feed) -> Capabilities {
    Capabilities {
        live: LiveCapability::None,
        poll_offset_ms: None,
        history_start: Some(feed.start.clone()),
        page_size: declaration(feed).ok().map(HistoryFeed::page_rows),
        request_budget: Some(u64::from(REQUEST_BUDGET)),
        empty_windows: false,
    }
}

fn window(start_minute: i64, end_minute: i64) -> Result<Window> {
    Window::new(
        u64::try_from(start_minute * MINUTE_MS)?,
        u64::try_from(end_minute * MINUTE_MS)?,
    )
    .map_err(|error| error.to_string().into())
}

fn plan(history: HistoryFeed<'_>, window: Window, now_ms: u64) -> Result<Plan> {
    history
        .plan(window, now_ms)
        .map_err(|error| format!("invalid Hyperliquid sync window: {error}").into())
}

pub(crate) fn first_retained_day(
    feed: &Feed,
    buckets: &[i64],
    now_ms: i64,
) -> Result<Option<String>> {
    let (Some(first), Some(last)) = (buckets.first(), buckets.last()) else {
        return Ok(None);
    };
    let history = declaration(feed)?;
    let now = u64::try_from(now_ms)?;
    let plan = plan(history, window(*first, last + feed.interval_minutes)?, now)?;
    let retained = i64::try_from(history.retention_start_ms(now))? / MINUTE_MS;
    plan.retention_limited
        .map(|_| date_label((retained + DAY - 1) / DAY * DAY))
        .transpose()
}

pub(crate) struct Hyperliquid<'a, F> {
    pub feed: &'a Feed,
    pub root: &'a Path,
    pub period: Period,
    pub min_free_bytes: u64,
    pub post: F,
}

fn capture_error(error: CaptureError) -> Box<dyn std::error::Error + Send + Sync> {
    match error {
        CaptureError::Transport(error) => Box::new(error),
        CaptureError::History(error) => Box::new(error),
        error => Box::new(error),
    }
}

pub(crate) fn tree_bytes(path: &Path) -> Result<u64> {
    fs::read_dir(path)?.try_fold(0_u64, |total, entry| {
        let entry = entry?;
        let metadata = entry.path().symlink_metadata()?;
        let size = if metadata.is_dir() {
            tree_bytes(&entry.path())?
        } else if metadata.is_file() {
            metadata.len()
        } else {
            return Err("unexpected entry in feed archive directory".into());
        };
        total
            .checked_add(size)
            .ok_or_else(|| "archive byte count overflow".into())
    })
}

impl<F> Fetcher for Hyperliquid<'_, F>
where
    F: FnMut(&InfoRequest<'_>) -> std::result::Result<RawResponse, CollectError>,
{
    fn run(&mut self, work: Work<'_>) -> Result<()> {
        if work.job.buckets_total <= 0 {
            return Err("period has no closed buckets within the feed history".into());
        }
        let history = declaration(self.feed)?;
        let interval = self.feed.interval_minutes;
        let start = self.period.bounds().0.max(date(&self.feed.start)?);
        let end = start + work.job.buckets_total * interval;
        let plan = plan(
            history,
            window(start, end)?,
            u64::try_from(crate::now_ms()?)?,
        )?;
        if let Some(limited) = plan.retention_limited {
            return Err(format!(
                "buckets before {} ms are outside Hyperliquid's 5000-candle retention",
                limited.end_ms()
            )
            .into());
        }
        let fetch = plan.fetch.ok_or("Hyperliquid plan has no fetch window")?;
        let feed_directory = self.root.join("feeds/hyperliquid").join(&self.feed.id);
        let directory = feed_directory.join(work.job.id.to_string());
        disk_guard(self.root, self.min_free_bytes)?;
        fs::create_dir_all(&directory)?;
        let guard = fs::File::open(&feed_directory)?;
        guard.try_lock()?;
        let mut remaining = self
            .feed
            .byte_budget
            .ok_or("missing Hyperliquid byte budget")?
            .checked_sub(tree_bytes(&feed_directory)?)
            .ok_or("Hyperliquid archive exceeds the feed byte budget")?;
        for page in history.pages(fetch) {
            (work.check_cancel)()?;
            let staging = tempfile::tempdir_in(&directory)?;
            let staged = staging.path().join("page");
            let result = history.archive_page(page, &staged, |request| (self.post)(request));
            if staged.join("manifest.json").exists() {
                remaining = remaining
                    .checked_sub(tree_bytes(&staged)?)
                    .ok_or("Hyperliquid archive exceeds the feed byte budget")?;
                fs::rename(
                    &staged,
                    directory.join(format!("{}-{}", page.start_ms(), page.end_ms())),
                )?;
                fs::File::open(&directory)?.sync_all()?;
            }
            let archived = result.map_err(capture_error)?;
            let page_start = i64::try_from(page.start_ms())? / MINUTE_MS;
            let page_end = i64::try_from(page.end_ms())? / MINUTE_MS;
            (work.record_window)(FetchedWindow {
                start: page_start,
                end: page_end,
                retrieved_at_ms: i64::try_from(archived.retrieved_at_ms)?,
                source_rtt_ms: i64::try_from(archived.round_trip_ms)?,
                last_candle_end_ms: Some(page_end * MINUTE_MS),
            })?;
            (work.progress)((page_end - start) / interval)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "hyperliquid_test.rs"]
mod tests;
