#![allow(clippy::indexing_slicing, clippy::panic, clippy::unwrap_used)]

use super::*;

const START: u64 = 1_735_689_600_000;

#[test]
fn normalizes_both_archive_timestamp_units() {
    for (date, start, zip, checksum) in [
        (
            "2024-12-31",
            START - DAY_MS,
            include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2024-12-31.zip").as_slice(),
            include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2024-12-31.zip.CHECKSUM")
                .as_slice(),
        ),
        (
            "2025-01-01",
            START,
            include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-01.zip").as_slice(),
            include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-01.zip.CHECKSUM")
                .as_slice(),
        ),
    ] {
        let unit = Unit::new(Feed::new("BTCUSDT", "1h").unwrap(), date).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (candles, _) = parse_zip(&unit, zip, checksum, dir.path(), parse_csv).unwrap();
        assert_eq!(candles.len(), 24);
        assert_eq!(candles[0].open_utc_ms, start);
        assert_eq!(candles[23].available_utc_ms, start + DAY_MS);
        let close_padding = if start < START { 1000 } else { 1 };
        assert_eq!(
            candles[23].venue_close_utc_us,
            (start + DAY_MS) * 1000 - close_padding
        );
    }
}

#[test]
fn checksum_and_missing_bar_quarantine_the_unit() {
    let dir = tempfile::tempdir().unwrap();
    let unit = Unit::new(Feed::new("BTCUSDT", "1h").unwrap(), "2024-12-31").unwrap();
    assert!(matches!(
        parse_zip(
            &unit,
            include_bytes!("../tests/fixtures/binance/corrupt.zip"),
            include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2024-12-31.zip.CHECKSUM"),
            dir.path(),
            parse_csv,
        ),
        Err(Failure::Checksum)
    ));
    let unit = Unit::new(Feed::new("BTCUSDT", "1h").unwrap(), "2025-01-02").unwrap();
    let (candles, hash) = parse_zip(
        &unit,
        include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-02.zip"),
        include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-02.zip.CHECKSUM"),
        dir.path(),
        parse_csv,
    )
    .unwrap();
    assert!(
        matches!(validate(&unit, &candles, &hash, &unit.archive_url()), Err(Failure::Quarantine(q))
        if q.reason == Reason::Gap && q.row == Some(12))
    );
}

fn response(status: u16, bytes: &[u8]) -> RawResponse {
    RawResponse {
        status,
        bytes: bytes.into(),
        received_ms: START + DAY_MS,
        round_trip_ms: 37,
    }
}

#[test]
fn archive_output_uses_existing_schema_and_skips_download_on_resume() {
    let dir = tempfile::tempdir().unwrap();
    let unit = Unit::new(Feed::new("BTCUSDT", "1h").unwrap(), "2025-01-01").unwrap();
    let outcome = collect(&unit, dir.path(), false, &mut |url, weight| {
        assert_eq!(weight, 1);
        Ok(response(
            200,
            if url.ends_with(".CHECKSUM") {
                include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-01.zip.CHECKSUM")
            } else {
                include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-01.zip")
            },
        ))
    })
    .unwrap();
    assert!(matches!(outcome, Outcome::Archived(24)));
    let archive = fs::read(dir.path().join("BTCUSDT-1h-2025-01-01.json")).unwrap();
    let archive = ValidatedArchive::from_json(&archive).unwrap();
    assert!(archive.as_of(START)[0].rows.is_empty());
    assert_eq!(archive.as_of(START + 3_600_000)[0].rows.len(), 1);
    let cached = collect(&unit, dir.path(), false, &mut |_, _| {
        panic!("covered period requested")
    })
    .unwrap();
    assert!(matches!(cached, Outcome::CachedArchive));
    let windows = unit.candle_windows(dir.path()).unwrap();
    assert_eq!(windows.len(), 1);
    let window = &windows[0];
    assert!(!window.from_rest);
    assert_eq!(window.start_ms, START);
    assert_eq!(window.end_ms, START + DAY_MS);
    assert_eq!(window.retrieved_at_ms, START + DAY_MS);
    assert_eq!(window.source_rtt_ms, 37);
}

#[test]
fn missing_daily_archive_uses_bounded_rest_only_when_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let unit = Unit::new(Feed::new("BTCUSDT", "1m").unwrap(), "2025-01-01").unwrap();
    let mut attempts = 0;
    let mut fetch = |url: &str, weight| {
        attempts += 1;
        if url.ends_with(".zip") {
            assert_eq!(weight, 1);
            return Ok(response(404, b""));
        }
        let (first, last) = match attempts {
            2 => (0, 1000),
            3 => (1000, 1440),
            _ => panic!("unexpected REST page"),
        };
        let start = START + first * 60_000;
        let end = START + last * 60_000 - 1;
        assert_eq!(weight, 2);
        assert!(url.contains(&format!("startTime={start}&endTime={end}&limit=1000")));
        let rows: Vec<_> = (first..last)
            .map(|row| {
                let at = START + row * 60_000;
                json!([
                    at,
                    "100",
                    "101",
                    "99",
                    "100",
                    "1",
                    at + 59_999,
                    "100",
                    2,
                    "0.5",
                    "50",
                    "0"
                ])
            })
            .collect();
        Ok(response(200, &serde_json::to_vec(&rows).unwrap()))
    };
    assert!(matches!(
        collect(&unit, dir.path(), true, &mut fetch),
        Ok(Outcome::Rest(1440))
    ));
    assert_eq!(attempts, 3);
    let windows = unit.candle_windows(dir.path()).unwrap();
    assert_eq!(windows.len(), 2);
    assert!(windows.iter().all(|window| window.from_rest));
    assert_eq!(windows[0].end_ms, windows[1].start_ms);
    assert_eq!(windows[1].end_ms, START + DAY_MS);

    let unit = Unit::new(unit.feed, "2025-01-02").unwrap();
    assert!(matches!(
        collect(&unit, dir.path(), false, &mut |url, _| {
            assert!(url.ends_with(".zip"));
            Ok(response(404, b""))
        }),
        Err(Failure::MissingArchive)
    ));
}

#[test]
fn quarantine_reasons_cover_malformed_row_and_unexplained_jump() {
    let dir = tempfile::tempdir().unwrap();
    let unit = Unit::new(Feed::new("BTCUSDT", "1h").unwrap(), "2025-01-01").unwrap();
    assert!(matches!(parse_csv("bad,row\n".as_bytes(), &unit, "hash"),
        Err(Failure::Quarantine(q)) if q.reason == Reason::MalformedArchive && q.row == Some(0)));
    let (mut candles, hash) = parse_zip(
        &unit,
        include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-01.zip"),
        include_bytes!("../tests/fixtures/binance/BTCUSDT-1h-2025-01-01.zip.CHECKSUM"),
        dir.path(),
        parse_csv,
    )
    .unwrap();
    candles[22].close = "105".into();
    assert!(
        matches!(validate(&unit, &candles, &hash, &unit.archive_url()),
        Err(Failure::Quarantine(q)) if q.reason == Reason::UnexplainedPriceJump && q.row == Some(22))
    );
}

#[test]
fn polling_records_window_timings_and_venue_close() {
    let dir = tempfile::tempdir().unwrap();
    let feed = Feed::new("BTCUSDT", "1m").unwrap();
    let close = START + 60_000;
    assert!(matches!(
        Unit::poll(feed.clone(), START, close + 4_999),
        Err(Failure::Declaration)
    ));
    let unit = Unit::poll(feed, START, close + 5_000).unwrap();
    let mut calls = 0;
    let result = collect(&unit, dir.path(), false, &mut |url, weight| {
        calls += 1;
        assert!(url.starts_with("https://data-api.binance.vision/api/v3/klines?"));
        assert_eq!(weight, 2);
        let rows = json!([[
            START,
            "100",
            "101",
            "99",
            "100",
            "1",
            close - 1,
            "100",
            2,
            "0.5",
            "50",
            "0"
        ]]);
        Ok(response(200, &serde_json::to_vec(&rows).unwrap()))
    })
    .unwrap();
    assert!(matches!(result, Outcome::Rest(1)));
    assert_eq!(calls, 1);
    let ledger =
        fs::read_to_string(dir.path().join(format!("{}.fetch.jsonl", unit.name()))).unwrap();
    assert_eq!(ledger.lines().count(), 1);
    let entry: Value = serde_json::from_str(&ledger).unwrap();
    assert_eq!(entry["window_start_utc_ms"], START);
    assert_eq!(entry["window_end_utc_ms"], close);
    assert_eq!(entry["retrieved_utc_ms"], START + DAY_MS);
    assert_eq!(entry["round_trip_ms"], 37);
    let metadata: Value = serde_json::from_slice(
        &fs::read(dir.path().join(format!("{}.provenance.json", unit.name()))).unwrap(),
    )
    .unwrap();
    assert_eq!(
        metadata["freshness"],
        json!({"live": "poll", "poll_offset_ms": 5000})
    );
    assert_eq!(metadata["live_eligible"], false);
    assert_eq!(
        metadata["candles"][0]["venue_close_utc_us"],
        (close - 1) * 1000
    );
}

#[test]
fn terminal_responses_are_logged_without_fallback() {
    for status in [403, 418, 429, 451] {
        let dir = tempfile::tempdir().unwrap();
        let unit = Unit::new(Feed::new("BTCUSDT", "1h").unwrap(), "2025-01-01").unwrap();
        let mut calls = 0;
        let failure = collect(&unit, dir.path(), true, &mut |_, _| {
            calls += 1;
            Ok(response(status, b""))
        })
        .unwrap_err();
        assert!(failure.stops_run());
        assert_eq!(calls, 1);
        let ledger =
            fs::read_to_string(dir.path().join(format!("{}.fetch.jsonl", unit.name()))).unwrap();
        let entry: Value = serde_json::from_str(&ledger).unwrap();
        assert_eq!(entry["status"], status);
        assert!(entry["sha256"].is_null());
        assert!(!dir.path().join(format!("{}.json", unit.name())).exists());
    }
}

#[test]
fn usd_m_archives_share_verification_and_cache_with_separate_identity() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        (
            UsdM::Klines,
            "BTCUSDT",
            "1d",
            include_bytes!("../tests/fixtures/binance/BTCUSDT-1d-2025-01-01.zip").as_slice(),
            include_bytes!("../tests/fixtures/binance/BTCUSDT-1d-2025-01-01.zip.CHECKSUM")
                .as_slice(),
        ),
        (
            UsdM::MarkPriceKlines,
            "ETHUSDT",
            "1d",
            include_bytes!("../tests/fixtures/binance/ETHUSDT-1d-2025-01-01.zip").as_slice(),
            include_bytes!("../tests/fixtures/binance/ETHUSDT-1d-2025-01-01.zip.CHECKSUM")
                .as_slice(),
        ),
        (
            UsdM::FundingRate,
            "SOLUSDT",
            "",
            include_bytes!("../tests/fixtures/binance/SOLUSDT-fundingRate-2025-01-01.zip")
                .as_slice(),
            include_bytes!("../tests/fixtures/binance/SOLUSDT-fundingRate-2025-01-01.zip.CHECKSUM")
                .as_slice(),
        ),
    ];
    for (dataset, symbol, interval, zip, checksum) in cases {
        let unit = Unit::new(
            Feed::usd_m(dataset, symbol, interval).unwrap(),
            "2025-01-01",
        )
        .unwrap();
        let url = unit.archive_url();
        assert!(url.contains(&format!("/futures/um/daily/{}/{symbol}/", dataset.path())));
        let mut calls = 0;
        let result = collect(&unit, dir.path(), true, &mut |requested, weight| {
            assert_eq!(weight, 1);
            calls += 1;
            if calls == 1 {
                assert_eq!(requested, url);
                Ok(response(200, zip))
            } else {
                assert_eq!(requested, format!("{url}.CHECKSUM"));
                Ok(response(200, checksum))
            }
        })
        .unwrap();
        assert_eq!(calls, 2);
        let path = dir.path().join(format!("{}.json", unit.stem()));
        if dataset == UsdM::FundingRate {
            assert!(matches!(result, Outcome::Archived(3)));
            let events = unit.load_funding(dir.path()).unwrap();
            assert_eq!(events[0].time_ms, START + 1);
            assert_eq!(
                events[0].rate.compare(&Dec::parse("-0.0001").unwrap()),
                std::cmp::Ordering::Equal
            );
        } else {
            assert!(matches!(result, Outcome::Archived(1)));
            assert!(ValidatedArchive::from_json(&fs::read(path).unwrap()).is_ok());
        }
        assert!(matches!(
            collect(&unit, dir.path(), true, &mut |_, _| panic!(
                "network on resume"
            )),
            Ok(Outcome::CachedArchive)
        ));
    }
}

#[test]
fn funding_quarantines_missing_or_repeated_settlements() {
    let unit = Unit::new(
        Feed::usd_m(UsdM::FundingRate, "BTCUSDT", "").unwrap(),
        "2025-01-01",
    )
    .unwrap();
    for (rows, reason) in [
        (
            format!("{START},8,0\n{},8,0\n", START + 16 * HOUR_MS),
            Reason::Gap,
        ),
        (
            format!("{START},8,0\n{START},8,0\n"),
            Reason::TimestampOrder,
        ),
        (format!("{START},8,NaN\n"), Reason::InvalidEvent),
    ] {
        assert!(
            matches!(parse_funding(rows.as_bytes(), &unit, "hash"), Err(Failure::Quarantine(q)) if q.reason == reason)
        );
    }
}

#[test]
fn usd_m_does_not_fall_back_to_spot_rest() {
    let dir = tempfile::tempdir().unwrap();
    let unit = Unit::new(
        Feed::usd_m(UsdM::Klines, "BTCUSDT", "1h").unwrap(),
        "2025-01-01",
    )
    .unwrap();
    let mut calls = 0;
    for status in [404, 429, 451] {
        let error = collect(&unit, dir.path(), true, &mut |url, _| {
            assert!(url.contains("/futures/um/"));
            calls += 1;
            Ok(response(status, b""))
        })
        .unwrap_err();
        assert_eq!(error.stops_run(), status != 404);
    }
    assert_eq!(calls, 3);
}

#[test]
fn monthly_archive_urls_and_cache_keys_keep_identical_symbols_apart() {
    let spot = Unit::new(Feed::new("BTCUSDT", "1h").unwrap(), "2025-01").unwrap();
    let trade = Unit::new(
        Feed::usd_m(UsdM::Klines, "BTCUSDT", "1h").unwrap(),
        "2025-01",
    )
    .unwrap();
    let mark = Unit::new(
        Feed::usd_m(UsdM::MarkPriceKlines, "BTCUSDT", "1h").unwrap(),
        "2025-01",
    )
    .unwrap();
    let funding = Unit::new(
        Feed::usd_m(UsdM::FundingRate, "BTCUSDT", "").unwrap(),
        "2025-01",
    )
    .unwrap();
    assert_eq!(
        trade.archive_url(),
        "https://data.binance.vision/data/futures/um/monthly/klines/BTCUSDT/1h/BTCUSDT-1h-2025-01.zip"
    );
    assert_eq!(
        mark.archive_url(),
        "https://data.binance.vision/data/futures/um/monthly/markPriceKlines/BTCUSDT/1h/BTCUSDT-1h-2025-01.zip"
    );
    assert_eq!(
        funding.archive_url(),
        "https://data.binance.vision/data/futures/um/monthly/fundingRate/BTCUSDT/BTCUSDT-fundingRate-2025-01.zip"
    );
    let keys = [spot.stem(), trade.stem(), mark.stem(), funding.stem()];
    assert_eq!(
        keys.iter().collect::<std::collections::BTreeSet<_>>().len(),
        keys.len()
    );
}

#[test]
fn configured_spot_symbol_stays_on_binance_archive() {
    let feed = Feed::new("ETHUSDT", "1h").unwrap();
    let unit = Unit::new(feed, "2025-01-01").unwrap();
    assert_eq!(
        unit.archive_url(),
        "https://data.binance.vision/data/spot/daily/klines/ETHUSDT/1h/ETHUSDT-1h-2025-01-01.zip"
    );
    for invalid in [
        "A",
        "A/B",
        "A%B",
        "ETHUSDT?x",
        "ethusdt",
        "ABC\0",
        &"A".repeat(33),
    ] {
        assert!(Feed::new(invalid, "1h").is_err());
    }
}
