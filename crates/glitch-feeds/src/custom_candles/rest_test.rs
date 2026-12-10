use super::*;

const ORIGIN: &str = "https://provider.example";

fn settings() -> Result<RestSettings> {
    Ok(serde_json::from_value(json!({
        "path_template": "/candles/{symbol}?interval={interval}&from={start_ms}&to={end_ms}&offset={offset}&limit={limit}",
        "rows": "/data/results",
        "time": "/0", "open": "/1", "high": "/2", "low": "/3", "close": "/4", "volume": "/5",
        "pagination": "offset",
    }))?)
}

#[test]
fn offset_requests_parse_wire_arrays_and_stop_on_short_page() -> Result<()> {
    let settings = settings()?;
    assert!(settings.valid(ORIGIN));
    let mut urls = Vec::new();
    let end = 51 * 60;
    let pages = settings.pages(ORIGIN, "ETH/USD", 60, 0..end, |url, offset, _| {
        urls.push(url.to_string());
        match offset {
            0 => {
                let mut rows: Vec<Value> =
                    serde_json::from_str(r#"[[0,"1.25",2,1,"1.5",4],[3600000,2,3,1,2,"0.01"]]"#)?;
                rows.extend((2..50).map(|hour| json!([hour * 3_600_000, 2, 3, 1, 2, 0])));
                Ok(json!({"data":{"results": rows}}))
            }
            50 => Ok(serde_json::from_str(
                r#"{"data":{"results":[["180000000",2,3,1,2,0]]}}"#,
            )?),
            _ => Err("unexpected page".into()),
        }
    })?;
    assert_eq!(
        urls,
        [
            "https://provider.example/candles/ETH%2FUSD?interval=60&from=0&to=183600000&offset=0&limit=50",
            "https://provider.example/candles/ETH%2FUSD?interval=60&from=0&to=183600000&offset=50&limit=50",
        ]
    );
    let candles = settings.rows(&serde_json::to_vec(&pages)?)?;
    assert_eq!(candles.len(), 51);
    assert_eq!(candles.first().ok_or("missing first candle")?.open, "1.25");
    assert_eq!(
        candles.last().ok_or("missing last candle")?.start_ms,
        180_000_000
    );
    let mock = settings.mock_pages(ORIGIN, "ETH/USD", 60, 0, end)?;
    assert_eq!(settings.rows(&serde_json::to_vec(&mock)?)?.len(), 51);
    Ok(())
}

#[test]
fn pagination_stops_on_transport_error_or_budget() -> Result<()> {
    let settings = settings()?;
    let mut calls = 0;
    assert!(
        settings
            .pages(ORIGIN, "ETH/USD", 60, 0..180, |_, _, _| {
                calls += 1;
                Err("HTTP 429".into())
            })
            .is_err()
    );
    assert_eq!(calls, 1);
    calls = 0;
    assert!(
        settings
            .pages(ORIGIN, "ETH/USD", 60, 0..180, |_, _, _| {
                calls += 1;
                Ok(json!({"data":{"results":vec![Value::Null; PAGE_SIZE]}}))
            })
            .is_err()
    );
    assert_eq!(calls, MAX_PAGES);
    Ok(())
}

#[test]
fn public_rest_dry_run_fetches_one_window_and_returns_normalized_rows() -> Result<()> {
    let settings = settings()?;
    let rows = settings.public_sample(ORIGIN, "ETH/USD", 60, 0, |url| {
        assert_eq!(
            url.as_str(),
            "https://provider.example/candles/ETH%2FUSD?interval=60&from=0&to=3600000&offset=0&limit=50"
        );
        Ok(br#"{"data":{"results":[[0,"1.25",2,1,"1.5",4]]}}"#.to_vec())
    })?;
    assert_eq!(rows.pointer("/0/open"), Some(&json!("1.25")));
    assert_eq!(rows.pointer("/0/start_ms"), Some(&json!(0)));
    Ok(())
}

#[test]
fn public_rest_dry_run_rejects_bad_samples_and_propagates_transport_failure() -> Result<()> {
    let settings = settings()?;
    for payload in [
        "invalid JSON",
        r#"{"data":{"results":[]}}"#,
        r#"{"data":{"results":[[0,2,3,1,2,0],[3600000,2,3,1,2,0]]}}"#,
        r#"{"data":{"results":[[3600000,2,3,1,2,0]]}}"#,
        r#"{"data":{"results":[[0,3,2,1,2,0]]}}"#,
    ] {
        assert!(
            settings
                .public_sample(ORIGIN, "ETH/USD", 60, 0, |_| Ok(payload
                    .as_bytes()
                    .to_vec()))
                .is_err(),
            "{payload}"
        );
    }
    let result = settings.public_sample(ORIGIN, "ETH/USD", 60, 0, |_| {
        Err("REST endpoint rate limited".into())
    });
    assert!(matches!(result, Err(error) if error.to_string() == "REST endpoint rate limited"));
    Ok(())
}
