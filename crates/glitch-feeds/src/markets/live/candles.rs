use glitch_collect::coinbase::{self, Candle, POLL_OFFSET_MS, PageResponse, Product, Window};

use super::*;

const STEP_SECONDS: u64 = 300;
const STEP_MS: u64 = STEP_SECONDS * 1000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

pub(super) fn poll_window(now_ms: i64) -> Option<Window> {
    let end = u64::try_from(now_ms).ok()?.checked_sub(POLL_OFFSET_MS)? / STEP_MS * STEP_SECONDS;
    (end > 0).then_some(Window {
        start: end.saturating_sub(DAY_MS / 1000),
        end,
    })
}

pub(super) struct CandlePage {
    received_ms: u64,
    rows: Vec<Candle>,
}

impl CandlePage {
    pub(super) fn parse(window: Window, response: PageResponse) -> Result<Self> {
        Ok(Self {
            received_ms: response.received_ms,
            rows: coinbase::normalize(
                Product::Btc,
                window,
                STEP_SECONDS,
                response.received_ms,
                &response.bytes,
            )?,
        })
    }

    pub(super) fn view(page: Option<&Self>, interval: i64, now: i64) -> Result<Value> {
        let now = u64::try_from(now)?;
        let interval = u64::try_from(interval)?;
        let end = now / interval * interval;
        let floor = now.saturating_sub(DAY_MS);
        let start = floor.div_ceil(interval) * interval;
        let page = page.filter(|page| page.received_ms <= now);
        let mut rows = Vec::new();
        let mut latest = None;
        for bucket in (start..end).step_by(usize::try_from(interval)?) {
            let row = page
                .map(|page| page.bucket(bucket, interval))
                .transpose()?
                .flatten();
            rows.push(match row {
                Some(row) => {
                    latest = Some(bucket + interval);
                    row
                }
                None => {
                    json!({"start_ms": bucket, "end_ms": bucket + interval, "status": "missing"})
                }
            });
        }
        let status = match latest {
            None => "missing",
            Some(last) if last < end && now >= end + STEP_MS + POLL_OFFSET_MS => "stale",
            Some(_) => "ok",
        };
        Ok(json!({
            "status": status, "interval_ms": interval, "source_time_ms": latest,
            "time_basis": "bucket_end", "received_at_ms": page.map(|page| page.received_ms),
            "candles": rows,
        }))
    }

    fn bucket(&self, start: u64, interval: u64) -> Result<Option<Value>> {
        let index = self.rows.partition_point(|row| row.start_ms < start);
        let count = usize::try_from(interval / STEP_MS)?;
        let Some(rows) = self.rows.get(index..index + count) else {
            return Ok(None);
        };
        let Some((first, rest)) = rows.split_first() else {
            return Ok(None);
        };
        if first.start_ms != start
            || rows
                .last()
                .is_none_or(|last| last.end_ms != start + interval)
        {
            return Ok(None);
        }
        // The normalizer enforces unique increasing UTC-aligned five-minute
        // buckets. A full count with these endpoints proves contiguous coverage.
        let (mut high, mut low, mut volume) = (
            Dec::parse(&first.high)?,
            Dec::parse(&first.low)?,
            Dec::parse(&first.volume)?,
        );
        let mut close = &first.close;
        for row in rest {
            high = max(high, Dec::parse(&row.high)?);
            low = min(low, Dec::parse(&row.low)?);
            volume = volume.checked_add(&Dec::parse(&row.volume)?)?;
            close = &row.close;
        }
        Ok(Some(json!({
            "start_ms": start, "end_ms": start + interval, "source_time_ms": start + interval,
            "status": "ok", "open": first.open, "high": text(high), "low": text(low),
            "close": close, "volume": text(volume),
        })))
    }
}
