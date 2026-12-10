use std::{fs, path::Path};

use serde_json::json;

use crate::{CandleWindow, InfoRequest, client::RawResponse};

use super::{CaptureError, Feed, HOUR, Interval, Page, Window, archive};

/// Archive a synthetic provider response using the normal request, decoder,
/// and manifest. An empty response is retained as a coverage failure.
pub fn capture(
    market: &str,
    interval: Option<Interval>,
    window: Window,
    received_ms: u64,
    directory: &Path,
    empty: bool,
) -> Result<(), CaptureError> {
    // Built-in archive fixtures can cover markets outside the managed feed census.
    let feed = Feed { market, interval };
    feed.check_window(window, received_ms)?;
    let start = window.start_ms();
    let end = window.end_ms();
    let request = match interval {
        Some(interval) => InfoRequest::CandleSnapshot {
            req: CandleWindow {
                coin: market,
                interval: interval.as_str(),
                start_time: start,
                end_time: end - 1,
            },
        },
        None => InfoRequest::FundingHistory {
            coin: market,
            start_time: start,
            end_time: end - 1,
        },
    };
    let response = RawResponse {
        status: 200,
        bytes: payload(market, interval, window, empty)?,
        received_ms,
        round_trip_ms: 18 + start / feed.step_ms() % 17,
    };
    let request = request.body()?;
    fs::create_dir(directory)?;
    archive::write(&directory.join("request.json"), &request)?;
    archive::record(
        feed,
        window,
        directory,
        &request,
        received_ms.saturating_sub(response.round_trip_ms),
        &response,
    )
}

/// Parse an in-memory wire-format example without creating archive evidence.
pub fn candle_sample(
    market: &str,
    interval: Interval,
    start_ms: u64,
) -> Result<Page, CaptureError> {
    sample(Feed::candles(market, interval)?, start_ms)
}

/// Parse an hourly funding example without creating archive evidence.
pub fn funding_sample(market: &str, start_ms: u64) -> Result<Page, CaptureError> {
    sample(Feed::funding(market)?, start_ms)
}

fn sample(feed: Feed<'_>, start_ms: u64) -> Result<Page, CaptureError> {
    let end_ms = start_ms.saturating_add(feed.step_ms());
    let window = Window::new(start_ms, end_ms)?;
    let bytes = payload(feed.market, feed.interval, window, false)?;
    Ok(feed.decode(window, end_ms, &bytes, &glitch_canon::sha256_hex(&bytes))?)
}

fn payload(
    market: &str,
    interval: Option<Interval>,
    window: Window,
    empty: bool,
) -> Result<Vec<u8>, serde_json::Error> {
    let start = window.start_ms();
    let end = window.end_ms();
    let step = interval.map_or(HOUR, Interval::step_ms);
    let rows: Vec<_> = (start..end)
        .step_by(step as usize)
        .take_while(|_| !empty)
        .map(|time| match interval {
            Some(interval) => {
                let [open, high, low, close] = crate::mock_candles::prices(time, step);
                json!({
                    "t": time, "T": time+step-1, "s": market, "i": interval.as_str(),
                    "o": open.to_string(), "h": high.to_string(), "l": low.to_string(),
                    "c": close.to_string(), "v": "12", "n": 5
                })
            }
            None => {
                json!({"coin": market, "time": time, "fundingRate": "0.0001", "premium": "0.0002"})
            }
        })
        .collect();
    serde_json::to_vec(&rows)
}

/// Timing from a validated response, or from the deliberately empty mock page.
pub fn receipt(directory: &Path) -> Result<(u64, u64), CaptureError> {
    #[derive(serde::Deserialize)]
    struct Receipt {
        retrieved_at_ms: u64,
        round_trip_ms: u64,
    }
    let record: Receipt = serde_json::from_slice(&fs::read(directory.join("manifest.json"))?)?;
    Ok((record.retrieved_at_ms, record.round_trip_ms))
}

#[cfg(test)]
#[allow(clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn funding_uses_the_production_decoder_and_manifest() {
        let path = tempfile::tempdir().unwrap();
        let directory = path.path().join("funding");
        capture(
            "BTC",
            None,
            Window::new(HOUR, 2 * HOUR).unwrap(),
            2 * HOUR,
            &directory,
            false,
        )
        .unwrap();
        let bytes = fs::read(directory.join("manifest.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(manifest["status"], "validated");
        assert_eq!(manifest["latest_funding_time_ms"], HOUR);
    }
}
