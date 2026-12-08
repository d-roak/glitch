use std::{
    fs::{self, File},
    path::Path,
};

use glitch_collect::hyperliquid_history::{CaptureError, HistoryError, Interval, Window, mock};

use crate::{
    Period, Result,
    coverage::{DAY, Feed},
    freshness::{FetchedWindow, MINUTE_MS},
    queue::{Capabilities, LiveCapability, Work},
    user_feeds::PREFIX,
};

const MARKER: &str = ".glitch-mock";
const SIGNATURE: &[u8] = b"glitch-feeds mock v1\n";

/// Hold the root lock before claiming an empty directory or opening its database.
pub(crate) fn prepare(root: &Path, database: &Path, enabled: bool) -> Result<File> {
    let root = root.canonicalize()?;
    if root
        .ancestors()
        .skip(1)
        .any(|path| path.join(MARKER).exists())
    {
        return Err("archive root is nested inside a mock root".into());
    }
    let marker = root.join(MARKER);
    let lock = File::open(&root)?;
    if enabled {
        lock.try_lock()?;
    } else {
        lock.try_lock_shared()?;
    }
    let parent = database
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !enabled {
        if marker.symlink_metadata().is_ok() || is_mock_path(database) {
            return Err("real feed workers cannot open mock evidence".into());
        }
        return Ok(lock);
    }
    if parent.canonicalize()? != root
        || database.file_name().and_then(|name| name.to_str()) != Some("jobs.sqlite3")
    {
        return Err("mock mode requires ARCHIVE_ROOT/jobs.sqlite3".into());
    }
    match marker.symlink_metadata() {
        Ok(metadata) if metadata.is_file() && fs::read(&marker)? == SIGNATURE => {}
        Ok(_) => return Err("invalid mock archive marker".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if fs::read_dir(&root)?.next().is_some() {
                return Err("mock mode requires an empty or marked archive root".into());
            }
            use std::io::Write;
            let mut file = File::create_new(marker)?;
            file.write_all(SIGNATURE)?;
            file.sync_all()?;
        }
        Err(error) => return Err(error.into()),
    }
    check_tree(&root, true)?;
    Ok(lock)
}

pub(crate) fn is_mock_path(path: &Path) -> bool {
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    path.canonicalize()
        .ok()
        .iter()
        .chain(parent.canonicalize().ok().iter())
        .any(|path| {
            path.ancestors().any(|parent| {
                parent.join(MARKER).exists() || parent.join(".glitch-lab-mock").exists()
            })
        })
}

fn check_tree(path: &Path, root: bool) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if root
            && !matches!(
                entry.file_name().to_str(),
                Some(
                    MARKER
                        | "jobs.sqlite3"
                        | "jobs.sqlite3-shm"
                        | "jobs.sqlite3-wal"
                        | "jobs.sqlite3-journal"
                        | "mock-research.sqlite3"
                        | "mock-research.sqlite3-journal"
                        | "feeds"
                )
            )
        {
            return Err("unexpected evidence in mock archive root".into());
        }
        if kind.is_dir() {
            check_tree(&entry.path(), false)?;
        } else if !kind.is_file() || std::os::unix::fs::MetadataExt::nlink(&entry.metadata()?) != 1
        {
            return Err("mock archives require unlinked local files".into());
        }
    }
    Ok(())
}

pub(crate) fn capabilities(feed: &Feed) -> Capabilities {
    let managed = feed.id.starts_with(PREFIX);
    Capabilities {
        live: if managed {
            LiveCapability::None
        } else {
            LiveCapability::Poll
        },
        poll_offset_ms: feed.keep_fresh.map(|_| 5_000),
        history_start: Some(feed.start.clone()),
        page_size: None,
        request_budget: None,
        empty_windows: !managed,
    }
}

fn hyperliquid_interval(minutes: i64) -> Result<Interval> {
    let step = u64::try_from(minutes)? * MINUTE_MS as u64;
    Interval::ALL
        .into_iter()
        .find(|interval| interval.step_ms() == step)
        .ok_or_else(|| "unsupported Hyperliquid interval".into())
}

pub(crate) fn hyperliquid_sample(
    market: &str,
    minutes: i64,
    start: i64,
) -> Result<serde_json::Value> {
    let interval = hyperliquid_interval(minutes)?;
    let page = mock::candle_sample(market, interval, u64::try_from(start * MINUTE_MS)?)?;
    let rows: Vec<_> = page
        .candles()
        .iter()
        .map(|row| {
            serde_json::json!({
                "start_ms": row.start_ms, "end_ms": row.end_ms,
                "open": row.open.to_canonical_string(), "high": row.high.to_canonical_string(),
                "low": row.low.to_canonical_string(), "close": row.close.to_canonical_string(),
                "volume": row.volume.to_canonical_string(), "trades": row.trades,
            })
        })
        .collect();
    Ok(serde_json::json!(rows))
}

pub(crate) fn hyperliquid_funding_sample(market: &str, start: i64) -> Result<serde_json::Value> {
    let page = mock::funding_sample(market, u64::try_from(start * MINUTE_MS)?)?;
    let rows: Vec<_> = page
        .funding()
        .iter()
        .map(|row| serde_json::json!({"time_ms": row.time_ms, "rate": row.rate.to_canonical_string()}))
        .collect();
    Ok(serde_json::json!(rows))
}

pub(crate) fn hyperliquid(
    feed: &Feed,
    root: &Path,
    period: Period,
    now: i64,
    work: Work<'_>,
) -> Result<()> {
    let scheduled = work.job.scheduled_bucket_end_ms.is_some();
    if scheduled && feed.id == "hl-sol-5m" {
        return Err("mock Hyperliquid source timed out".into());
    }
    let step = feed.interval_minutes;
    let available_through = if feed.id == "hl-eth-5m" {
        (now / MINUTE_MS / step - 4) * step
    } else {
        i64::MAX
    };
    let interval = if matches!(
        feed.fetcher,
        Some(crate::coverage::FetcherName::MockHyperliquidFunding)
    ) {
        None
    } else {
        Some(hyperliquid_interval(step)?)
    };
    let managed = feed.id.starts_with(PREFIX);
    let feed_directory = root.join("feeds/hyperliquid").join(&feed.id);
    let directory = feed_directory.join(work.job.id.to_string());
    fs::create_dir_all(&directory)?;
    let mut remaining_bytes = if managed {
        let used = archive_size(&feed_directory)?;
        Some(
            feed.byte_budget
                .ok_or("missing Hyperliquid archive budget")?
                .checked_sub(used)
                .ok_or("Hyperliquid archive exceeds the feed byte budget")?,
        )
    } else {
        None
    };
    let buckets = match work.job.scheduled_bucket_end_ms {
        Some(close) => vec![close / MINUTE_MS - step],
        None => feed
            .expected_at(period, now)?
            .into_iter()
            .take(usize::try_from(work.job.buckets_total)?)
            .collect(),
    };
    let mut remaining = buckets.as_slice();
    let mut done = 0;
    while let Some((&start, tail)) = remaining.split_first() {
        (work.check_cancel)()?;
        // Keep pages within a UTC day and never claim coverage across a session break.
        let adjacent = tail
            .iter()
            .enumerate()
            .take_while(|(index, minute)| {
                **minute / DAY == start / DAY
                    && (**minute < available_through) == (start < available_through)
                    && **minute == start + (*index as i64 + 1) * step
            })
            .count();
        let count = adjacent + 1;
        let end = start + i64::try_from(count)? * step;
        let path = directory.join(start.to_string());
        // The lagging source withholds recent observations even during a
        // manual sync. Historical scenarios also have whole days without data.
        let (month_start, _) = period.bounds();
        let empty = start >= available_through
            || (!managed && !scheduled && [3, 10, 17].contains(&((start - month_start) / DAY)));
        let staging = if managed {
            Some(tempfile::tempdir_in(&directory)?)
        } else {
            None
        };
        let capture_path = staging
            .as_ref()
            .map_or_else(|| path.clone(), |temp| temp.path().join("page"));
        let result = mock::capture(
            &feed.instrument,
            interval,
            Window::new(
                u64::try_from(start * MINUTE_MS)?,
                u64::try_from(end * MINUTE_MS)?,
            )?,
            u64::try_from(now)?,
            &capture_path,
            empty,
        );
        match result {
            Err(CaptureError::History(HistoryError::Coverage)) if empty => {}
            other => other?,
        }
        if let Some(budget) = &mut remaining_bytes {
            *budget = budget
                .checked_sub(crate::coinbase::archive_bytes(&capture_path)?)
                .ok_or("Hyperliquid archive exceeds the feed byte budget")?;
            fs::rename(capture_path, &path)?;
            File::open(&directory)?.sync_all()?;
        }
        let (retrieved, rtt) = mock::receipt(&path)?;
        (work.record_window)(FetchedWindow {
            start,
            end,
            retrieved_at_ms: i64::try_from(retrieved)?,
            source_rtt_ms: i64::try_from(rtt)?,
            // The ledger tracks the end of the validated bucket for either dataset.
            last_candle_end_ms: Some(if empty { 0 } else { end * MINUTE_MS }),
        })?;
        done += i64::try_from(count)?;
        (work.progress)(done)?;
        remaining = remaining.get(count..).ok_or("invalid mock page length")?;
    }
    Ok(())
}

fn archive_size(path: &Path) -> Result<u64> {
    fs::read_dir(path)?.try_fold(0_u64, |total, entry| {
        let entry = entry?;
        let size = match entry.file_type()? {
            kind if kind.is_dir() => archive_size(&entry.path())?,
            kind if kind.is_file() => entry.metadata()?.len(),
            _ => return Err("unexpected entry in Hyperliquid archive".into()),
        };
        total
            .checked_add(size)
            .ok_or_else(|| "archive byte count overflow".into())
    })
}

pub(crate) fn backtest_path(id: &str) -> std::path::PathBuf {
    Path::new("feeds/mock-backtests").join(format!("{id}.json"))
}

/// Materialize a deterministic two-day hourly fixture per eligible archive ID.
pub(crate) fn prepare_backtests(root: &Path, registry: &crate::coverage::Registry) -> Result<()> {
    for feed in registry.0.values() {
        if feed.hourly_backtest_archive().is_none() {
            continue;
        }
        write_backtest_fixture(root, feed, 48)?;
    }
    Ok(())
}

pub(crate) fn write_backtest_fixture(root: &Path, feed: &Feed, hours: i64) -> Result<()> {
    let start = crate::coverage::date(&feed.start)? * MINUTE_MS;
    let hour = 60 * MINUTE_MS;
    let mut candles = Vec::new();
    let mut funding = Vec::new();
    for index in 0..hours {
        let time = start + index * hour;
        let open = 100 + (index - 23).max(0);
        candles.push(serde_json::json!({
            "start_ms": time, "end_ms": time + hour,
            "open": open.to_string(), "high": (open + 1).to_string(),
            "low": (open - 1).to_string(), "close": (open + 1).to_string(),
            "volume": "12", "trades": 5,
        }));
        funding.push(serde_json::json!({"time_ms": time, "rate": "0.0001", "premium": "0"}));
    }
    let path = root.join(backtest_path(&feed.id));
    let parent = path.parent().ok_or("missing mock backtest directory")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(
        &mut tmp,
        &serde_json::json!({
            "schema_version": 1, "mock": true, "network": "mock", "source": "glitch-feeds/mock-backtest-v1",
            "coin": feed.instrument, "interval": "1h",
            "start_ms": start, "end_ms": start + hours * hour, "fetched_at_ms": start + hours * hour,
            "candles": candles, "funding": funding,
        }),
    )?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{Api, coverage::Registry, http::now_ms, queue::Queue};
    use rusqlite::Connection;

    #[test]
    fn owns_only_a_marked_root_and_never_adopts_an_existing_database() -> Result<()> {
        let path = tempfile::tempdir()?;
        let root = path.path().join("mock");
        fs::create_dir(&root)?;
        let db = root.join("jobs.sqlite3");
        fs::write(&db, "real evidence")?;
        assert!(prepare(&root, &db, true).is_err());
        assert!(!root.join(MARKER).exists());
        fs::remove_file(&db)?;
        assert!(prepare(&root, &path.path().join("jobs.sqlite3"), true).is_err());
        drop(prepare(&root, &db, true)?);
        assert!(prepare(&root, &db, false).is_err());
        assert!(prepare(path.path(), &db, false).is_err());
        std::os::unix::fs::symlink(path.path().join("real.sqlite3"), &db)?;
        assert!(prepare(&root, &db, true).is_err());
        Ok(())
    }

    #[test]
    fn builtins_sync_and_keep_fresh_through_measured_offline_responses() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut registry = Registry::parse(include_str!("../../../config/data-feeds.toml"))?;
        registry.0.values_mut().for_each(Feed::enable_mock);
        assert!(registry.0.values().all(|feed| feed.fetcher.is_some()));
        let api = Api {
            registry,
            root: root.path().into(),
            queue: Queue::new(Connection::open_in_memory()?)?,
            min_free_bytes: 0,
            mock: true,
        };
        let period = Period::parse("2026-09")?;
        for id in ["hl-xyz-sp500-5m", "cb-btc-1h"] {
            let expected = api.registry.0[id].expected_at(period, now_ms()?)?;
            let job = api.queue.enqueue(id, period, expected.len())?;
            assert!(api.run_next()?);
            assert!(
                api.queue
                    .list()?
                    .iter()
                    .any(|entry| entry.id == job && entry.state == "done")
            );
        }
        let get = |path| {
            api.respond(
                &format!("GET {path} HTTP/1.1\r\nHost: localhost"),
                b"",
                "localhost",
            )
        };
        let (code, detail) = get("/api/feeds/hl-xyz-sp500-5m?period=2026-09");
        assert_eq!(code, 200);
        assert_eq!(detail["mock"], true);
        assert_eq!(detail["status"], "partial");
        assert_eq!(detail["live_eligible"], false);
        assert_eq!(
            detail["buckets"]["gaps"].as_array().unwrap().len(),
            3 * 24 * 12
        );
        assert!(detail["source_rtt_ms"].as_i64().unwrap() > 0);
        assert!(detail["ingest_latency_p95_ms"].as_i64().unwrap() > 0);
        let now = now_ms()?;
        let current = Period::containing(now / MINUTE_MS)?;
        let expected = api.registry.0["hl-eth-5m"].expected_at(current, now)?;
        api.queue.enqueue("hl-eth-5m", current, expected.len())?;
        assert!(api.run_next()?);
        api.run_scheduled(now_ms()?, || Ok(true))?;
        let (_, jobs) = get("/api/jobs");
        assert_eq!(jobs["mock"], true);
        assert_eq!(jobs["schedules"].as_array().unwrap().len(), 3);
        let (_, health) = get("/api/health");
        let affected = health["feeds"].as_array().unwrap();
        assert_eq!(affected.len(), 2);
        for (id, state) in [("hl-eth-5m", "lagging"), ("hl-sol-5m", "stalled")] {
            assert!(
                affected
                    .iter()
                    .any(|row| row["id"] == id && row["follow_state"] == state)
            );
        }
        Ok(())
    }
}
