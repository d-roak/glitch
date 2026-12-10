use super::{BASIS, Dec, Observation, RETENTION, Result, Value, json, text, unsupported};
use crate::markets::{max, min};

pub(super) fn response(history: &[Observation], interval: i64, now: i64) -> Result<Value> {
    if !history.iter().any(|row| row.trades.is_some())
        || !history.iter().any(|row| row.parent_hash.is_some())
    {
        return Ok(unsupported());
    }

    let end = now / interval * interval;
    let floor = now.saturating_sub(RETENTION).max(0);
    let first = ((floor + interval - 1) / interval) * interval;
    let mut rows = Vec::new();
    let mut latest = None;
    for start in (first..end).step_by(usize::try_from(interval)?) {
        let stop = start + interval;
        rows.push(match bucket(history, start, stop)? {
            Some(candle) => {
                latest = Some((stop, candle.source));
                candle.view(start, stop)
            }
            None => json!({"start_ms": start, "end_ms": stop, "status": "missing"}),
        });
    }
    let status = match latest {
        None => "missing",
        Some((stop, _)) if stop < end => "stale",
        Some(_) => "ok",
    };
    Ok(json!({
        "captured": true, "status": status, "interval_ms": interval, "time_basis": BASIS,
        "source_time_ms": latest.map(|(_, source)| source), "candles": rows,
    }))
}

fn bucket(history: &[Observation], start: i64, stop: i64) -> Result<Option<Candle>> {
    let first = history.partition_point(|row| row.time < start);
    let after = history.partition_point(|row| row.time < stop);
    let Some(before) = first.checked_sub(1) else {
        return Ok(None);
    };
    let Some(linked) = history.get(before..=after) else {
        return Ok(None);
    };
    // A block on each side proves the UTC boundaries. Every intervening
    // block must belong to the same sequence and have complete usable logs.
    if linked.windows(2).any(|pair| {
        matches!(pair, [left, right]
            if left.number.checked_add(1) != Some(right.number)
                || right.parent_hash.as_deref() != Some(left.hash.as_str()))
    }) {
        return Ok(None);
    }

    let mut candle: Option<Candle> = None;
    for block in linked.iter().skip(1).take(after - first) {
        let Some(prices) = block
            .trades
            .as_ref()
            .and_then(super::trades::BlockTrades::complete_prices)
        else {
            return Ok(None);
        };
        for (price, size, source) in prices {
            let price = Dec::parse(price)?;
            let size = Dec::parse(size)?;
            match &mut candle {
                Some(row) => {
                    row.high = max(row.high, price);
                    row.low = min(row.low, price);
                    row.close = price;
                    row.volume = row.volume.checked_add(&size)?;
                    row.source = source;
                }
                None => {
                    candle = Some(Candle {
                        open: price,
                        high: price,
                        low: price,
                        close: price,
                        volume: size,
                        source,
                    });
                }
            }
        }
    }
    Ok(candle)
}

struct Candle {
    open: Dec,
    high: Dec,
    low: Dec,
    close: Dec,
    volume: Dec,
    source: i64,
}

impl Candle {
    fn view(self, start: i64, end: i64) -> Value {
        json!({
            "status": "ok", "start_ms": start, "end_ms": end, "source_time_ms": self.source,
            "open": text(self.open), "high": text(self.high), "low": text(self.low),
            "close": text(self.close), "volume": text(self.volume),
        })
    }
}
