use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use glitch_canon::sha256_hex;
use serde_json::{Value, json};

use crate::{
    BudgetScope, CandleWindow, InfoRequest, PublicClient,
    client::{RawResponse, epoch_ms},
};

use super::{FUNDING_SLOTS, Feed, HOUR, HistoryError, Window};

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error(transparent)]
    Transport(#[from] crate::Error),
    #[error(transparent)]
    History(#[from] HistoryError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// One immutable capture of a requested window. Reuse the client and budget
/// across feeds so a terminal response stops the run.
pub struct Capture<'a, 'b> {
    pub client: &'a mut PublicClient,
    pub budget: &'a mut BudgetScope<'b>,
}

impl Capture<'_, '_> {
    pub fn sync(
        &mut self,
        feed: Feed<'_>,
        requested: Window,
        output: &Path,
    ) -> Result<(), CaptureError> {
        let planned_at = epoch_ms()?;
        let plan = feed.plan(requested, planned_at)?;
        fs::create_dir(output)?;
        write_json(
            &output.join("plan.json"),
            &json!({
                "schema_version": 1,
                "url": self.client.endpoint(),
                "market": feed.market,
                "kind": if feed.interval.is_some() { "candles" } else { "funding" },
                "interval": feed.interval.map(super::Interval::as_str),
                "planned_at_ms": planned_at,
                "freshness": feed.freshness(),
                "live_eligible": false,
                "coverage": plan,
            }),
        )?;
        let result = match plan.fetch {
            Some(window) => self.fetch(feed, window, output),
            None => Ok(()),
        };
        write_json(
            &output.join("outcome.json"),
            &json!({
                "status": match (&result, plan.retention_limited) {
                    (Err(_), _) => "failed",
                    (Ok(()), Some(_)) => "retention-limited",
                    (Ok(()), None) => "complete",
                },
                "error": result.as_ref().err().map(ToString::to_string),
            }),
        )?;
        result
    }

    fn fetch(&mut self, feed: Feed<'_>, window: Window, output: &Path) -> Result<(), CaptureError> {
        let mut start = window.start_ms;
        while start < window.end_ms {
            let end = match feed.interval {
                Some(_) => window.end_ms,
                None => (start + FUNDING_SLOTS * HOUR).min(window.end_ms),
            };
            let request = match feed.interval {
                Some(interval) => InfoRequest::CandleSnapshot {
                    req: CandleWindow {
                        coin: feed.market,
                        interval: interval.as_str(),
                        start_time: start,
                        end_time: end - 1,
                    },
                },
                None => InfoRequest::FundingHistory {
                    coin: feed.market,
                    start_time: start,
                    end_time: end - 1,
                },
            };
            let path = output.join(format!("page-{start}"));
            fs::create_dir(&path)?;
            let request_bytes = request.body()?;
            write(&path.join("request.json"), &request_bytes)?;
            let started_ms = epoch_ms()?;
            let (response, round_trip_ms) = self.client.post_history(&request, self.budget)?;
            record(
                feed,
                Window::new(start, end)?,
                &path,
                &request_bytes,
                started_ms,
                &response,
                round_trip_ms,
            )?;
            start = end;
        }
        Ok(())
    }
}

fn record(
    feed: Feed<'_>,
    window: Window,
    path: &Path,
    request_bytes: &[u8],
    started_ms: u64,
    response: &RawResponse,
    round_trip_ms: u64,
) -> Result<(), CaptureError> {
    let response_path = path.join("response.json");
    let digest = sha256_hex(&response.bytes);
    write(&response_path, &response.bytes)?;
    let result = feed.decode(
        window,
        response.received_ms,
        &fs::read(response_path)?,
        &digest,
    );
    let mut series_digest = None;
    if let Ok(page) = &result
        && let Some(series) = page.series_archive()
    {
        write(&path.join("series.json"), series)?;
        series_digest = Some(sha256_hex(series));
    }
    write_json(
        &path.join("manifest.json"),
        &json!({
            "window": window,
            "started_ms": started_ms,
            "retrieved_at_ms": response.received_ms,
            "round_trip_ms": round_trip_ms,
            "latest_venue_close_ms": result.as_ref().ok()
                .and_then(|page| page.candles().last())
                .map(|candle| candle.end_ms - 1),
            "latest_funding_time_ms": result.as_ref().ok()
                .and_then(|page| page.funding().last())
                .map(|funding| funding.time_ms),
            "http_status": response.status,
            "request_sha256": sha256_hex(request_bytes),
            "response_sha256": digest,
            "series_sha256": series_digest,
            "status": if result.is_ok() { "validated" } else { "quarantined" },
            "error": result.as_ref().err().map(ToString::to_string),
        }),
    )?;
    result?;
    Ok(())
}

fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn write_json(path: &Path, value: &Value) -> Result<(), CaptureError> {
    let temporary = path.with_extension("json.tmp");
    write(&temporary, &serde_json::to_vec_pretty(value)?)?;
    fs::rename(temporary, path)?;
    File::open(
        path.parent()
            .ok_or_else(|| io::Error::other("missing archive parent"))?,
    )?
    .sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hyperliquid_history::Interval;

    #[test]
    fn commits_hashes_and_preserves_a_quarantined_response() -> Result<(), CaptureError> {
        let dir = tempfile::tempdir()?;
        let feed = Feed::candles("BTC", Interval::Minute)?;
        let request = br#"{"type":"candleSnapshot"}"#;
        for (name, fixture, end, valid) in [
            (
                "valid",
                include_bytes!("../../tests/fixtures/hyperliquid/candles.json").as_slice(),
                3_720_000,
                true,
            ),
            (
                "invalid",
                include_bytes!("../../tests/fixtures/hyperliquid/malformed.json").as_slice(),
                3_660_000,
                false,
            ),
        ] {
            let path = dir.path().join(name);
            fs::create_dir(&path)?;
            let raw = RawResponse {
                status: 200,
                bytes: fixture.to_vec(),
                received_ms: 3_720_010,
            };
            let result = record(
                feed,
                Window::new(3_600_000, end)?,
                &path,
                request,
                3_720_000,
                &raw,
                8,
            );
            assert_eq!(result.is_ok(), valid);
            assert_eq!(fs::read(path.join("response.json"))?, fixture);
            assert_eq!(path.join("series.json").exists(), valid);
            let manifest: Value = serde_json::from_slice(&fs::read(path.join("manifest.json"))?)?;
            let status = if valid { "validated" } else { "quarantined" };
            assert_eq!(manifest.get("retrieved_at_ms"), Some(&json!(3_720_010)));
            assert_eq!(manifest.get("round_trip_ms"), Some(&json!(8)));
            let close = if valid { json!(3_719_999) } else { Value::Null };
            assert_eq!(manifest.get("latest_venue_close_ms"), Some(&close));
            assert_eq!(manifest.get("status"), Some(&json!(status)));
            assert_eq!(
                manifest.get("response_sha256"),
                Some(&json!(sha256_hex(fixture)))
            );
        }
        Ok(())
    }
}
