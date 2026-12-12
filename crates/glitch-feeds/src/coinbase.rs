use std::{fs, path::Path};

use glitch_collect::coinbase::{Backfill, PAGE_SIZE, POLL_OFFSET_MS, PageResponse, Product};

use crate::{
    Period, Result,
    coverage::{DAY, Feed},
    freshness::{FetchedWindow, MINUTE_MS},
    queue::{Capabilities, Fetcher, LiveCapability, Work},
};

pub(crate) const REQUEST_BUDGET: u16 = 155;

pub(crate) struct Coinbase<'a, F> {
    pub feed: &'a Feed,
    pub root: &'a Path,
    pub period: Period,
    pub min_free_bytes: u64,
    pub fetch: F,
}

pub(crate) fn capabilities(feed: &Feed) -> Capabilities {
    Capabilities {
        live: LiveCapability::Poll,
        poll_offset_ms: Some(POLL_OFFSET_MS),
        history_start: Some(feed.start.clone()),
        page_size: Some(PAGE_SIZE),
        request_budget: Some(u64::from(REQUEST_BUDGET)),
        empty_windows: true,
    }
}

impl<F> Fetcher for Coinbase<'_, F>
where
    F: FnMut(Backfill) -> std::result::Result<PageResponse, glitch_collect::Error>,
{
    fn run(&mut self, work: Work<'_>) -> Result<()> {
        if work.job.buckets_total == 0 {
            return Err("period has no completed UTC days within the feed history".into());
        }
        let directory = self.root.join("feeds/coinbase").join(&self.feed.id);
        disk_guard(self.root, self.min_free_bytes)?;
        fs::create_dir_all(&directory)?;
        let guard = fs::File::open(&directory)?;
        guard.try_lock()?;
        let limit = self
            .feed
            .byte_budget
            .ok_or("missing Coinbase byte budget")?;
        let mut remaining = limit
            .checked_sub(archive_bytes(&directory)?)
            .ok_or("Coinbase archive exceeds the feed byte budget")?;

        let product: Product = self.feed.instrument.parse()?;
        let interval = self.feed.interval_minutes;
        let granularity = u64::try_from(interval * 60)?;
        let start = match work.job.scheduled_bucket_end_ms {
            Some(close) => close / MINUTE_MS - interval,
            None => self
                .period
                .bounds()
                .0
                .max(crate::coverage::date(&self.feed.start)?),
        };
        let end = start + work.job.buckets_total * interval;
        let mut cursor = start;
        while cursor < end {
            (work.check_cancel)()?;
            let day_end = (cursor / DAY + 1) * DAY;
            let page_end = end
                .min(day_end)
                .min(cursor + i64::try_from(PAGE_SIZE)? * interval);
            let request = Backfill::new(
                product,
                granularity,
                u64::try_from(cursor * 60)?,
                u64::try_from(page_end * 60)?,
            )?;
            let (page, written) =
                request.collect_page(&directory, remaining, || (self.fetch)(request))?;
            remaining -= written;
            (work.record_window)(FetchedWindow {
                start: cursor,
                end: page_end,
                retrieved_at_ms: i64::try_from(page.retrieved_at_ms)?,
                source_rtt_ms: i64::try_from(page.round_trip_ms)?,
                last_candle_end_ms: Some(i64::try_from(
                    page.candles.last().map_or(0, |row| row.end_ms),
                )?),
            })?;
            cursor = page_end;
            (work.progress)((cursor - start) / interval)?;
        }
        Ok(())
    }
}

pub(crate) fn archive_bytes(directory: &Path) -> Result<u64> {
    fs::read_dir(directory)?.try_fold(0_u64, |total, entry| {
        let metadata = entry?.path().symlink_metadata()?;
        if !metadata.is_file() {
            return Err("unexpected entry in feed archive directory".into());
        }
        total
            .checked_add(metadata.len())
            .ok_or_else(|| "archive byte count overflow".into())
    })
}

pub(crate) fn disk_guard(root: &Path, floor: u64) -> Result<()> {
    let output = std::process::Command::new("df")
        .args(["-Pk", "."])
        .env("LC_ALL", "C")
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        return Err("could not check archive free disk space".into());
    }
    let report = std::str::from_utf8(&output.stdout)?;
    let free_kib: u64 = report
        .lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().nth(3))
        .ok_or("invalid free disk space report")?
        .parse()?;
    if free_kib.saturating_mul(1024) < floor {
        return Err("archive free disk space is below the declared floor".into());
    }
    Ok(())
}

pub(crate) fn stale(now: i64, last_bucket_end: Option<i64>) -> bool {
    let last_complete_day_end = now / MINUTE_MS / DAY * DAY * MINUTE_MS;
    last_bucket_end.is_none_or(|last| last <= last_complete_day_end - DAY * MINUTE_MS)
}
