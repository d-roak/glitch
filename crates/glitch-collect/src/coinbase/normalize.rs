use super::{Error, MAX_UTC_S, PAGE_SIZE, Product, Window};
use glitch_data::archived_series::{Quarantine, Reason, ValidatedArchive};
use glitch_num::Dec;
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};

type WireCandle<'a> = (
    u64,
    &'a RawValue,
    &'a RawValue,
    &'a RawValue,
    &'a RawValue,
    &'a RawValue,
);

/// Exact USD OHLC and base-asset volume for a complete historical bucket.
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Candle {
    pub start_ms: u64,
    pub end_ms: u64,
    pub open: String,
    pub high: String,
    pub low: String,
    pub close: String,
    pub volume: String,
}

pub fn normalize(
    product: Product,
    window: Window,
    granularity: u64,
    received_ms: u64,
    bytes: &[u8],
) -> Result<Vec<Candle>, Error> {
    if !window.valid(granularity) || window.end - window.start > PAGE_SIZE * granularity {
        return Err(Error::InvalidCoinbaseRequest);
    }
    let reject = |reason, row| {
        Error::CoinbaseQuarantine(Quarantine {
            source_sha256: glitch_canon::sha256_hex(bytes),
            reason,
            instrument: Some(product.id().into()),
            row,
        })
    };
    if !(window.end * 1000..=MAX_UTC_S * 1000 + 999).contains(&received_ms) {
        return Err(reject(Reason::InvalidPublicationTime, None));
    }
    let raw: Vec<WireCandle<'_>> =
        serde_json::from_slice(bytes).map_err(|_| reject(Reason::MalformedArchive, None))?;
    if raw.len() > PAGE_SIZE as usize {
        return Err(reject(Reason::MalformedArchive, None));
    }
    let mut rows = Vec::new();
    for (index, (start, low, high, open, close, volume)) in raw.into_iter().enumerate() {
        if start > MAX_UTC_S || !start.is_multiple_of(granularity) {
            return Err(reject(Reason::InvalidTimestamp, Some(index)));
        }
        if !(window.start..window.end).contains(&start) {
            continue;
        }
        let price =
            |value| exact(value, true).ok_or_else(|| reject(Reason::InvalidPrice, Some(index)));
        let (low, low_value) = price(low)?;
        let (high, high_value) = price(high)?;
        let (open, open_value) = price(open)?;
        let (close, close_value) = price(close)?;
        if [open_value, close_value]
            .iter()
            .any(|value| value.compare(&low_value).is_lt() || value.compare(&high_value).is_gt())
        {
            return Err(reject(Reason::InvalidPrice, Some(index)));
        }
        let (volume, _) =
            exact(volume, false).ok_or_else(|| reject(Reason::InvalidVolume, Some(index)))?;
        rows.push(Candle {
            start_ms: start * 1000,
            end_ms: (start + granularity) * 1000,
            open,
            high,
            low,
            close,
            volume,
        });
    }
    rows.sort_unstable_by_key(|row| row.start_ms);
    if !rows.is_empty() {
        // Sparse coverage comes from the successful window record. The archive
        // validator still checks observed rows, chronology and price jumps.
        let observations: Vec<_> = rows
            .iter()
            .map(|row| {
                json!({
                    "observed_at_utc_ms": row.end_ms,
                    "public_at_utc_ms": received_ms,
                    "price": row.close,
                    "volume": row.volume,
                })
            })
            .collect();
        let archive = serde_json::to_vec(&json!({
            "schema_version": 1,
            "census_source": "Coinbase Exchange products/candles",
            "census": [product.id()],
            "series": [{
                "instrument": product.id(), "status": "active",
                "listed_public_at_utc_ms": 0, "status_public_at_utc_ms": 0,
                "max_gap_ms": (window.end - window.start) * 1000,
                "max_volume": "999999999999999999999999.999999999999999999999999",
                "events": [], "rows": observations,
            }],
        }))?;
        ValidatedArchive::from_json(&archive)
            .map_err(|failure| reject(failure.reason, failure.row))?;
    }
    Ok(rows)
}

fn exact(raw: &RawValue, positive: bool) -> Option<(String, Dec)> {
    let text = raw.get();
    // Unsigned JSON numbers only. Preserve their decimal value without a float.
    if !text.as_bytes().first()?.is_ascii_digit() || text.len() > 64 {
        return None;
    }
    let number = Dec::parse(text).ok()?;
    if positive && !number.compare(&Dec::parse("0").ok()?).is_gt() {
        return None;
    }
    let canonical = number.to_canonical_string();
    let plain = if let Some((coefficient, exponent)) = canonical.split_once('E') {
        let exponent: i32 = exponent.parse().ok()?;
        let (whole, fractional) = coefficient.split_once('.').unwrap_or((coefficient, ""));
        let digits = format!("{whole}{fractional}");
        let point = whole.len() as i32 + exponent;
        if !(-24..=24).contains(&point) {
            return None;
        }
        if point <= 0 {
            format!("0.{}{digits}", "0".repeat((-point) as usize))
        } else if point as usize >= digits.len() {
            format!("{digits}{}", "0".repeat(point as usize - digits.len()))
        } else {
            let (whole, fractional) = digits.split_at(point as usize);
            format!("{whole}.{fractional}")
        }
    } else {
        canonical
    };
    let (whole, fractional) = plain.split_once('.').unwrap_or((&plain, ""));
    (whole.len() <= 24 && fractional.len() <= 24).then_some((plain, number))
}
