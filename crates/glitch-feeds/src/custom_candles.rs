use glitch_num::Dec;
use serde::Serialize;

use crate::Result;

pub(crate) mod definition;
mod rest;

pub(crate) use definition::RestDefinition;

pub(crate) trait Connector {
    fn schema() -> serde_json::Value;

    fn sample(
        &self,
        fetch: impl FnOnce(&url::Url, Option<&str>) -> Result<Vec<u8>>,
    ) -> Result<serde_json::Value>;
}

pub(crate) const REST_MAX_PAGES: u16 = rest::MAX_PAGES as u16;
pub(crate) use rest::RestSettings;

#[derive(Serialize)]
pub(crate) struct Candle {
    start_ms: i64,
    end_ms: i64,
    open: String,
    high: String,
    low: String,
    close: String,
    volume: String,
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
            let volume = Dec::parse(&row.volume)?;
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

#[cfg(test)]
#[path = "custom_candles_test.rs"]
mod tests;
