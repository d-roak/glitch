#![allow(clippy::unwrap_used)]

use glitch_canon::sha256_hex;
use glitch_collect::hyperliquid_history::{Feed, HistoryError, Interval, Window};
use glitch_data::archived_series::ValidatedArchive;

const CANDLES: &[u8] = include_bytes!("fixtures/hyperliquid/candles.json");
const FUNDING: &[u8] = include_bytes!("fixtures/hyperliquid/funding.json");
const MALFORMED: &[u8] = include_bytes!("fixtures/hyperliquid/malformed.json");

fn candle_feed() -> Feed<'static> {
    Feed::candles("BTC", Interval::Minute).unwrap()
}

#[test]
fn normalizes_closed_candles_into_the_existing_archive_gate() {
    let feed = candle_feed();
    let window = Window::new(3_600_000, 3_720_000).unwrap();
    let page = feed
        .decode(window, 3_720_010, CANDLES, &sha256_hex(CANDLES))
        .unwrap();
    let candles = page.candles();
    assert_eq!(candles.len(), 2);
    assert_eq!(candles.first().unwrap().end_ms, 3_660_000);
    assert_eq!(candles.first().unwrap().close.to_canonical_string(), "101");
    let archive = ValidatedArchive::from_json(page.series_archive().unwrap()).unwrap();
    assert!(archive.as_of(3_720_009).is_empty());
    assert_eq!(archive.as_of(3_720_010).first().unwrap().rows.len(), 2);
}

#[test]
fn funding_keeps_the_venue_timestamp_and_signed_rate() {
    let feed = Feed::funding("BTC").unwrap();
    let window = Window::new(3_600_000, 10_800_000).unwrap();
    let page = feed
        .decode(window, 10_800_000, FUNDING, &sha256_hex(FUNDING))
        .unwrap();
    assert_eq!(page.funding().len(), 2);
    let first = page.funding().first().unwrap();
    assert_eq!(first.time_ms, 3_600_004);
    assert_eq!(first.rate.to_canonical_string(), "-0.000012");
}

#[test]
fn clips_only_the_unrecoverable_prefix_and_skips_a_fully_expired_window() {
    let feed = candle_feed();
    let now = 5_010 * 60_000 + 12;
    let requested = Window::new(0, 60 * 60_000).unwrap();
    let plan = feed.plan(requested, now).unwrap();
    assert_eq!(
        plan.retention_limited,
        Some(Window::new(0, 11 * 60_000).unwrap())
    );
    assert_eq!(
        plan.fetch,
        Some(Window::new(11 * 60_000, 60 * 60_000).unwrap())
    );
    let expired = Window::new(0, 60_000).unwrap();
    let plan = feed.plan(expired, now).unwrap();
    assert_eq!(plan.retention_limited, Some(expired));
    assert_eq!(plan.fetch, None);
    assert_eq!(
        Feed::funding("BTC")
            .unwrap()
            .plan(expired, now)
            .unwrap_err()
            .to_string(),
        "invalid history window or interval alignment"
    );
}

#[test]
fn quarantines_malformed_rows_and_rejects_tampered_bytes() {
    let feed = candle_feed();
    let window = Window::new(3_600_000, 3_660_000).unwrap();
    assert!(matches!(
        feed.decode(window, 3_720_000, MALFORMED, &sha256_hex(MALFORMED)),
        Err(HistoryError::Row { index: 0 })
    ));
    assert!(matches!(
        feed.decode(window, 3_720_000, MALFORMED, &sha256_hex(CANDLES)),
        Err(HistoryError::Checksum)
    ));
}

#[test]
fn declares_rolling_windows_for_the_full_feed_census() {
    let now = 4 * 86_400_000 + 39 * 60_000;
    for market in glitch_collect::hyperliquid_history::MARKETS {
        for interval in Interval::ALL {
            let feed = Feed::candles(market, interval).unwrap();
            let window = feed.keep_fresh_window(now).unwrap();
            assert!(window.end_ms() <= now);
            assert!(window.end_ms().is_multiple_of(interval.step_ms()));
            assert_eq!(window.end_ms() - window.start_ms(), 3 * feed.cadence_ms());
            assert_eq!(feed.plan(window, now).unwrap().fetch, Some(window));
        }
        let funding = Feed::funding(market).unwrap();
        assert_eq!(funding.cadence_ms(), 3_600_000);
    }
    assert_eq!(candle_feed().cadence_ms(), 15 * 60_000);
    assert!(matches!(
        Feed::funding("UNKNOWN"),
        Err(HistoryError::Market)
    ));
}

#[test]
fn does_not_count_incomplete_or_duplicate_funding_as_coverage() {
    let feed = Feed::funding("BTC").unwrap();
    let window = Window::new(3_600_000, 10_800_000).unwrap();
    for (bytes, missing) in [
        (br#"[]"#.as_slice(), true),
        (
            br#"[{"coin":"BTC","fundingRate":"0","premium":"0","time":3600000},
              {"coin":"BTC","fundingRate":"0","premium":"0","time":3600000}]"#,
            false,
        ),
    ] {
        let result = feed.decode(window, 10_800_000, bytes, &sha256_hex(bytes));
        if missing {
            assert!(matches!(result, Err(HistoryError::Coverage)));
        } else {
            assert!(matches!(result, Err(HistoryError::Row { index: 1 })));
        }
    }
}

#[test]
fn keep_fresh_waits_for_the_declared_poll_offset() {
    let feed = candle_feed();
    let boundary = 3_720_000;
    let freshness = feed.freshness();
    assert_eq!(
        freshness.live,
        glitch_collect::hyperliquid_history::LiveCapability::Poll
    );
    assert_eq!(freshness.poll_offset_ms, 5_000);
    assert_eq!(
        feed.keep_fresh_window(boundary + 4_999).unwrap().end_ms(),
        boundary - 60_000
    );
    assert_eq!(
        feed.keep_fresh_window(boundary + 5_000).unwrap().end_ms(),
        boundary
    );
}

#[test]
fn pages_split_at_the_provider_row_cap() {
    let hour = 3_600_000;
    let funding = Feed::funding("BTC").unwrap();
    let month = Window::new(0, 744 * hour).unwrap();
    let pages = funding.pages(month);
    assert_eq!(
        pages,
        [
            Window::new(0, 499 * hour).unwrap(),
            Window::new(499 * hour, 744 * hour).unwrap()
        ]
    );
    let candles = Feed::candles("BTC", Interval::Minute).unwrap();
    assert_eq!(
        candles.pages(Window::new(0, 7_000 * 60_000).unwrap()).len(),
        2
    );
    assert_eq!(Interval::from_minutes(240), Some(Interval::FourHours));
    assert_eq!(Interval::from_minutes(3), None);
    assert_eq!(Interval::from_minutes(u64::MAX), None);
}

#[test]
fn archive_page_refuses_a_window_above_the_row_cap_before_any_request() {
    let directory = tempfile::tempdir().unwrap();
    let funding = Feed::funding("BTC").unwrap();
    let window = Window::new(0, 500 * 3_600_000).unwrap();
    let mut calls = 0;
    let result = funding.archive_page(window, &directory.path().join("page"), |_| {
        calls += 1;
        Err(glitch_collect::Error::InvalidFeedUrl)
    });
    assert!(matches!(
        result,
        Err(glitch_collect::hyperliquid_history::CaptureError::History(
            HistoryError::Window
        ))
    ));
    assert!(!directory.path().join("page").exists());
    assert_eq!(calls, 0);
}

#[test]
fn archive_page_records_the_request_response_and_validated_manifest() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("page");
    let archived = candle_feed()
        .archive_page(Window::new(3_600_000, 3_720_000).unwrap(), &path, |request| {
            assert_eq!(
                serde_json::to_value(request).unwrap(),
                serde_json::json!({"type": "candleSnapshot", "req": {
                    "coin": "BTC", "interval": "1m", "startTime": 3_600_000, "endTime": 3_719_999,
                }})
            );
            Ok(glitch_collect::RawResponse {
                status: 200,
                bytes: CANDLES.to_vec(),
                received_ms: 3_720_010,
                round_trip_ms: 9,
            })
        })
        .unwrap();
    assert_eq!(archived.page.candles().len(), 2);
    assert_eq!(
        (archived.retrieved_at_ms, archived.round_trip_ms),
        (3_720_010, 9)
    );
    for file in [
        "request.json",
        "response.json",
        "manifest.json",
        "series.json",
    ] {
        assert!(path.join(file).exists(), "{file}");
    }
}
