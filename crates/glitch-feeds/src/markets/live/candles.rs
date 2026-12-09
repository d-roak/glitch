use glitch_collect::coinbase::{self, Candle, POLL_OFFSET_MS, PageResponse};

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
    pub(super) fn parse(product: Product, window: Window, response: PageResponse) -> Result<Self> {
        Ok(Self {
            received_ms: response.received_ms,
            rows: coinbase::normalize(
                product,
                window,
                STEP_SECONDS,
                response.received_ms,
                &response.bytes,
            )?,
        })
    }
    pub(super) fn contains_end(&self, end: u64) -> bool {
        self.rows.iter().any(|row| row.end_ms == end * 1000)
    }
}

#[derive(Default)]
pub(super) struct CandleHistory {
    rows: BTreeMap<u64, (u64, Candle)>,
    received_ms: Option<u64>,
}

impl CandleHistory {
    pub(super) fn record(&mut self, page: CandlePage) -> Result<()> {
        if self.received_ms.is_some_and(|last| page.received_ms < last) {
            return Err("market candle receipt time regressed".into());
        }
        let floor = page.received_ms.saturating_sub(DAY_MS);
        self.rows.retain(|start, _| *start >= floor);
        for row in page.rows.into_iter().filter(|row| row.start_ms >= floor) {
            if self
                .rows
                .get(&row.start_ms)
                .is_none_or(|(_, old)| *old != row)
            {
                drop(self.rows.insert(row.start_ms, (page.received_ms, row)));
            }
        }
        self.received_ms = Some(page.received_ms);
        Ok(())
    }

    pub(super) fn view(&self, interval: i64, now: i64) -> Result<Value> {
        let now = u64::try_from(now)?;
        let interval = u64::try_from(interval)?;
        let end = now / interval * interval;
        let floor = now.saturating_sub(DAY_MS);
        let start = floor.div_ceil(interval) * interval;
        let mut rows = Vec::new();
        let mut latest = None;
        let mut received = None;
        for bucket in (start..end).step_by(usize::try_from(interval)?) {
            rows.push(match self.bucket(bucket, interval, now)? {
                Some((row, receipt)) => {
                    latest = Some(bucket + interval);
                    received = received.max(Some(receipt));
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
            "time_basis": "bucket_end", "received_at_ms": received,
            "candles": rows,
        }))
    }

    fn bucket(&self, start: u64, interval: u64, now: u64) -> Result<Option<(Value, u64)>> {
        let end = start + interval;
        let mut rows = self.rows.range(start..end).map(|(_, row)| row);
        let Some((first_receipt, first)) = rows.next() else {
            return Ok(None);
        };
        // A normalized bucket has one row per five-minute boundary. Each
        // constituent must be present and visible before aggregating.
        let (count, receipt) = rows
            .clone()
            .fold((1_u64, *first_receipt), |(count, receipt), (next, _)| {
                (count + 1, receipt.max(*next))
            });
        if count != interval / STEP_MS || receipt > now {
            return Ok(None);
        }
        let (mut high, mut low, mut volume) = (
            Dec::parse(&first.high)?,
            Dec::parse(&first.low)?,
            Dec::parse(&first.volume)?,
        );
        let mut close = &first.close;
        for (_, row) in rows {
            high = max(high, Dec::parse(&row.high)?);
            low = min(low, Dec::parse(&row.low)?);
            volume = volume.checked_add(&Dec::parse(&row.volume)?)?;
            close = &row.close;
        }
        Ok(Some((
            json!({
                "start_ms": start, "end_ms": start + interval, "source_time_ms": start + interval,
                "received_at_ms": receipt, "status": "ok", "open": first.open, "high": text(high), "low": text(low),
                "close": close, "volume": text(volume),
            }),
            receipt,
        )))
    }
}
