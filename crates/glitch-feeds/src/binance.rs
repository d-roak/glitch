use std::{fs, path::Path};

use glitch_collect::{
    Error, RequestBudget,
    binance::{CandleWindow, Collector, Failure, Feed as BinanceFeed, Unit, UsdM},
};

use crate::{
    Period, Result,
    coinbase::{archive_bytes, disk_guard},
    coverage::{DAY, Feed, FetcherName, date, date_label},
    freshness::{FetchedWindow, MINUTE_MS},
    queue::{Capabilities, Fetcher, LiveCapability, Work},
};

const REQUEST_BUDGET: u16 = 124;
// Reserve room for a day's artifacts, including atomic-write scratch files.
const DAY_RESERVE: u64 = 64 * 1024 * 1024;

pub(crate) fn capabilities(feed: &Feed) -> Capabilities {
    Capabilities {
        live: LiveCapability::None,
        poll_offset_ms: None,
        history_start: Some(feed.start.clone()),
        page_size: Some(1000),
        request_budget: Some(u64::from(REQUEST_BUDGET)),
        empty_windows: false,
    }
}

pub(crate) struct Binance<'a, F> {
    pub feed: &'a Feed,
    pub root: &'a Path,
    pub period: Period,
    pub min_free_bytes: u64,
    pub collect: F,
}

pub(crate) fn collector() -> Result<impl FnMut(&Unit, &Path, bool) -> Result<Vec<CandleWindow>>> {
    let mut budget = RequestBudget::new(REQUEST_BUDGET)?;
    let mut collector = None;
    Ok(move |unit: &Unit, directory: &Path, allow_rest| {
        let client = match &mut collector {
            Some(client) => client,
            slot @ None => slot.insert(Collector::new()?),
        };
        match client.collect(unit, directory, allow_rest, &mut budget.scope()) {
            Ok(_) => Ok(unit.collected_windows(directory)?),
            Err(Failure::Request(Error::RateLimited)) => Err(Error::RateLimited.into()),
            Err(error) => Err(error.into()),
        }
    })
}

pub(crate) fn declaration(
    fetcher: FetcherName,
    instrument: &str,
    interval: i64,
) -> Result<(BinanceFeed, &'static str)> {
    let venue_interval = match interval {
        1 => "1m",
        5 => "5m",
        15 => "15m",
        60 => "1h",
        240 => "4h",
        1440 => "1d",
        _ => return Err("invalid Binance interval".into()),
    };
    match fetcher {
        FetcherName::BinanceKlines => Ok((
            BinanceFeed::new(instrument, venue_interval)?,
            "feeds/binance",
        )),
        FetcherName::BinanceUsdMKlines => Ok((
            BinanceFeed::usd_m(UsdM::Klines, instrument, venue_interval)?,
            "feeds/binance-usd-m",
        )),
        FetcherName::BinanceUsdMMarkPriceKlines => Ok((
            BinanceFeed::usd_m(UsdM::MarkPriceKlines, instrument, venue_interval)?,
            "feeds/binance-usd-m-mark-price",
        )),
        FetcherName::BinanceUsdMFunding => Ok((
            BinanceFeed::usd_m(UsdM::FundingRate, instrument, "")?,
            "feeds/binance-usd-m-funding",
        )),
        _ => Err("invalid Binance fetcher".into()),
    }
}

impl<F> Fetcher for Binance<'_, F>
where
    F: FnMut(&Unit, &Path, bool) -> Result<Vec<CandleWindow>>,
{
    fn run(&mut self, work: Work<'_>) -> Result<()> {
        if work.job.buckets_total == 0 {
            return Err("period has no completed UTC days within the feed history".into());
        }
        let interval = self.feed.interval_minutes;
        let fetcher = self.feed.fetcher.ok_or("missing Binance fetcher")?;
        let (feed, archive) = declaration(fetcher, &self.feed.instrument, interval)?;
        let directory = self.root.join(archive).join(&self.feed.id);
        fs::create_dir_all(&directory)?;
        let guard = fs::File::open(&directory)?;
        guard.try_lock()?;
        let limit = self.feed.byte_budget.ok_or("missing Binance byte budget")?;
        let start = self.period.bounds().0.max(date(&self.feed.start)?);
        let days = work.job.buckets_total / (DAY / interval);
        let mut allow_rest = matches!(fetcher, FetcherName::BinanceKlines);
        let monthly = self.feed.monthly_sync();
        let units = if monthly { 1 } else { days };
        for day in (0..units).rev() {
            (work.check_cancel)()?;
            disk_guard(self.root, self.min_free_bytes.saturating_add(DAY_RESERVE))?;
            if archive_bytes(&directory)?.saturating_add(DAY_RESERVE) > limit {
                return Err("Binance archive has insufficient space within its byte budget".into());
            }
            let label = if monthly {
                if !self.feed.sync_allowed(self.period, crate::now_ms()?)? {
                    return Err(
                        "funding requires a complete UTC calendar month within feed history".into(),
                    );
                }
                self.period.to_string()
            } else {
                date_label(start + day * DAY)?
            };
            let unit = Unit::new(feed.clone(), &label)?;
            let windows = (self.collect)(&unit, &directory, allow_rest)?;
            // The archive download and REST fallback have distinct source windows.
            // Disable fallback for older days once a published archive is found.
            if let Some(source) = windows.first() {
                allow_rest &= source.from_rest;
            }
            for window in windows {
                let start = i64::try_from(window.start_ms)? / MINUTE_MS;
                let end = i64::try_from(window.end_ms)? / MINUTE_MS;
                (work.record_window)(FetchedWindow {
                    start,
                    end,
                    retrieved_at_ms: i64::try_from(window.retrieved_at_ms)?,
                    source_rtt_ms: i64::try_from(window.source_rtt_ms)?,
                    last_candle_end_ms: (!monthly).then_some(i64::try_from(window.end_ms)?),
                })?;
            }
            let done = if monthly {
                work.job.buckets_total
            } else {
                (days - day) * (DAY / interval)
            };
            (work.progress)(done)?;
        }
        Ok(())
    }
}
