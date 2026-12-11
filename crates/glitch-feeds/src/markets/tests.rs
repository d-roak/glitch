#![allow(clippy::indexing_slicing)]

use super::*;

const NOW: i64 = 1_800_000_012_345;

fn mock() -> Result<MarketData> {
    MockMarkets::with_fees("4.5,10,60")
        .map(Box::new)
        .map(MarketData::Mock)
}

#[test]
fn quote_walks_levels_and_charges_the_fee_on_each_side() -> Result<()> {
    let levels = [Level::parse("100", "0.5")?, Level::parse("110", "1")?];
    let size = Dec::parse("1")?;
    let bps = Dec::parse("100")?;
    let ask = quote(&levels, size, fee_multiplier(bps, true)?)?.view();
    let bid = quote(&levels, size, fee_multiplier(bps, false)?)?.view();
    assert_eq!(ask["gross_price"], "105.00000000");
    assert_eq!(ask["price"], "106.05000000");
    assert_eq!(bid["price"], "103.95000000");
    let unavailable = quote(&levels, Dec::parse("2")?, fee_multiplier(bps, true)?)?.view();
    assert_eq!(
        unavailable,
        json!({"status": "insufficient_depth", "available_size": "1.5"})
    );
    Ok(())
}

#[test]
fn market_routes_return_bounded_repeatable_venue_samples() -> Result<()> {
    let market = mock()?;
    let (_, catalog) = market.route("/api/markets", "", NOW)?;
    assert_eq!(catalog["label"], "MOCK DATA");
    assert_eq!(
        catalog["markets"][0]["venues"].as_array().map(Vec::len),
        Some(3)
    );
    let path = "/api/markets/BTC-USD/quotes";
    let query = "size=0.1&window=24h";
    let (code, response) = market.route(path, query, NOW)?;
    assert_eq!(code, 200);
    assert_eq!(response, market.route(path, query, NOW + 1000)?.1);
    let series = response["venues"]
        .as_array()
        .ok_or("missing quote venues")?;
    for venue in series {
        let points = venue["points"].as_array().ok_or("missing quote points")?;
        assert_eq!(points.len(), 1440);
        assert_eq!(points[0]["sample_time_ms"], (NOW / MINUTE - 1439) * MINUTE);
        assert_eq!(points[1439]["source_time_ms"], NOW / MINUTE * MINUTE);
        assert_eq!(points[1439]["bid"]["status"], "ok");
    }
    assert_eq!(response["ranking"][0]["venue"], "hyperliquid");
    assert_eq!(response["reference_mid"]["venue"], "coinbase");
    let (_, unavailable) = market.route(path, "size=9&window=5m", NOW)?;
    assert_eq!(unavailable["ranking"], json!([]));
    assert_eq!(
        unavailable["venues"][0]["points"][0]["ask"]["status"],
        "insufficient_depth"
    );
    Ok(())
}

#[test]
fn venue_routes_share_trade_clock_and_expose_depth_and_unsupported_stats() -> Result<()> {
    let market = mock()?;
    let latest = NOW / MINUTE * MINUTE;
    for venue in VENUES {
        let path = format!("/api/markets/BTC-USD/venues/{}", venue.id());
        let (_, book) = market.route(&format!("{path}/book"), "", NOW)?;
        assert_eq!(book["source_time_ms"], latest);
        assert_eq!(book["bids"][0]["cumulative_size"], "0.25");
        assert_eq!(book["bids"][1]["cumulative_size"], "0.60");
        let (_, trades) = market.route(&format!("{path}/trades"), "", NOW)?;
        assert_eq!(trades["trades"][49]["source_time_ms"], latest);
        let (_, candles) = market.route(&format!("{path}/candles"), "interval=5m", NOW)?;
        let rows = candles["candles"].as_array().ok_or("missing candles")?;
        let last = rows.last().ok_or("missing last candle")?;
        assert!(rows.len() <= 288);
        assert_eq!(last["end_ms"], latest / (5 * MINUTE) * 5 * MINUTE);
        let start = last["start_ms"].as_i64().ok_or("missing candle start")?;
        assert_eq!(last["open"], text(wire::trade(venue, start)?.level.price));
        assert_eq!(last["source_time_ms"], start + 4 * MINUTE);
        let (_, stats) = market.route(&format!("{path}/stats"), "", NOW)?;
        assert_eq!(stats["volume_24h"]["source_time_ms"], latest);
        if matches!(venue, Venue::Hyperliquid) {
            assert_eq!(stats["funding_countdown"]["source_time_ms"], NOW);
        } else {
            assert_eq!(stats["funding"], json!({"status": "not_supported"}));
        }
    }
    let (_, depth) = market.route("/api/markets/BTC-USD/depth", "", NOW)?;
    let coinbase = &depth["venues"][2];
    assert!(
        coinbase["bids"][0]["offset_bps"]
            .as_str()
            .is_some_and(|offset| offset.starts_with('-'))
    );
    assert_eq!(coinbase["asks"][1]["cumulative_size"], "0.60");
    assert_eq!(
        wire::book(Venue::Coinbase, latest)?.view(latest + STALE_AFTER + 1)?["status"],
        "stale"
    );
    assert_eq!(
        wire::book(Venue::Coinbase, latest)?.view(latest - 1)?["status"],
        "missing"
    );
    Ok(())
}

#[test]
fn rejects_bad_parameters_and_unconfigured_venues() -> Result<()> {
    for invalid in ["4.5,10", "0,0,-1", "0,0,1000.00000001", "0,0,1e2"] {
        assert!(MockMarkets::with_fees(invalid).is_err());
    }
    let market = mock()?;
    for invalid in [
        "size=0&window=5m",
        "size=1e2&window=5m",
        "size=1&window=1y",
        "size=1&size=2&window=5m",
        "size=1&window=5m&extra=1",
        "size=999999999999999999999999&window=5m",
    ] {
        assert_eq!(
            market.route("/api/markets/BTC-USD/quotes", invalid, NOW)?.0,
            400
        );
    }
    assert_eq!(
        market
            .route("/api/markets/BTC-USD/venues/uniswap/book", "", NOW)?
            .0,
        404
    );
    assert_eq!(
        market
            .route(
                "/api/markets/BTC-USD/venues/coinbase/candles",
                "interval=999h",
                NOW
            )?
            .0,
        400
    );
    Ok(())
}

#[test]
fn http_uses_shared_access_checks_and_disables_market_sources_outside_mock() -> Result<()> {
    use crate::{Queue, Registry, http::Api};
    let mut api = Api {
        registry: Registry::parse(include_str!("../../../../config/data-feeds.toml"))?,
        root: std::path::PathBuf::new(),
        queue: Queue::new(rusqlite::Connection::open_in_memory()?)?,
        min_free_bytes: 0,
        mock: false,
        markets: None,
        live_sources: None,
        news: None,
    };
    let get = "GET /api/markets HTTP/1.1\r\nHost: localhost";
    let (status, catalog) = api.respond(get, b"", "localhost");
    assert_eq!(status, 200);
    assert_eq!(catalog["mock"], false);
    assert_eq!(catalog["status"], "not_supported");
    assert!(catalog["markets"].as_array().is_some_and(|pairs| {
        !pairs.is_empty() && pairs.iter().all(|pair| pair["class"] == "rwa")
    }));
    assert_eq!(
        api.respond(
            "GET /api/markets/BTC-USD/quotes HTTP/1.1\r\nHost: localhost",
            b"",
            "localhost",
        )
        .0,
        404
    );
    api.mock = true;
    api.markets = Some(mock()?);
    assert_eq!(api.respond(get, b"", "localhost").1["label"], "MOCK DATA");
    assert_eq!(api.respond(get, b"", "different-host").0, 403);
    let cross_origin = format!("{get}\r\nOrigin: https://other.example");
    assert_eq!(api.respond(&cross_origin, b"", "localhost").0, 403);
    let post = "POST /api/markets HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost";
    assert_eq!(api.respond(post, b"", "localhost").0, 405);
    Ok(())
}

#[test]
fn pamm_ladder_preserves_observed_sizes_and_block_time() -> Result<()> {
    let market = mock()?;
    let (_, catalog) = market.route("/api/markets", "", NOW)?;
    assert_eq!(catalog["markets"][1]["pair"], "ETH-USDC");
    assert_eq!(catalog["markets"][1]["venues"][1]["kind"], "pamm");
    let path = "/api/markets/ETH-USDC/venues/mock-pamm-b";
    let (_, book) = market.route(&format!("{path}/book"), "", NOW)?;
    assert_eq!(book["status"], "stale");
    assert_eq!(book["source_time_ms"], 1_735_689_600_000_i64);
    assert_eq!(book["block"], "0x1500000");
    assert_eq!(book["block_hash"], format!("0x{}", "11".repeat(32)));
    assert_eq!(book["block_base_fee_wei"], "20000000000");
    assert_eq!(
        book["quotes"][0]["estimated_base_fee_wei"],
        "1640000000000000"
    );
    assert_eq!(book["quotes"].as_array().map(Vec::len), Some(4));
    assert_eq!(book["quotes"][0]["size"], "0.098000000000000000");
    assert_eq!(book["quotes"][0]["ask"]["price"], "2551.02040816");
    assert_eq!(book["quotes"][0]["bid"]["status"], "missing");
    assert_eq!(book["quotes"][1]["size"], "0.100000000000000000");
    assert_eq!(book["quotes"][1]["bid"]["price"], "2480.00000000");
    assert_eq!(book["quotes"][1]["ask"]["status"], "missing");
    assert_eq!(book["failures"].as_array().map(Vec::len), Some(2));
    assert_eq!(book["failures"][0]["reason"], "reverted");
    assert_eq!(book["failures"][1]["amount_in_atomic"], "12500000000");
    for (path, query) in [
        (format!("{path}/candles"), "interval=1h"),
        (format!("{path}/trades"), ""),
        (format!("{path}/stats"), ""),
    ] {
        let (code, response) = market.route(&path, query, NOW)?;
        assert_eq!(code, 200);
        assert_eq!(response["label"], "MOCK DATA");
        assert_eq!(response["status"], "not_supported");
        assert!(response.get("reference_mid").is_none());
    }
    assert_eq!(market.route(&format!("{path}/candles"), "", NOW)?.0, 400);
    assert_eq!(
        market
            .route("/api/markets/ETH-USDC/venues/unknown/book", "", NOW)?
            .0,
        404
    );
    Ok(())
}

#[test]
fn pamm_trades_report_block_order_token_units_and_freshness() -> Result<()> {
    let market = mock()?;
    let path = "/api/markets/ETH-USDC/venues/mock-pamm-a/trades";
    let source = 1_735_689_600_000_i64;
    let (code, response) = market.route(path, "", NOW)?;
    assert_eq!(code, 200);
    assert_eq!(response["label"], "MOCK DATA");
    assert_eq!(response["status"], "stale");
    assert_eq!(response["source_time_ms"], source);
    assert_eq!(response["time_basis"], "block");
    assert_eq!(response["block"], "0x1500000");
    assert_eq!(response["block_hash"], format!("0x{}", "11".repeat(32)));
    assert!(response["costs"]["label"].as_str().is_some());
    let rows = response["trades"].as_array().ok_or("missing trades")?;
    assert_eq!(rows.len(), 2);
    for (row, (side, price, index)) in rows
        .iter()
        .zip([("buy", "2490.00000000", 1), ("sell", "2480.00000000", 2)])
    {
        assert_eq!(row["id"], format!("0x{index:064x}:{index}"));
        assert_eq!(row["source_time_ms"], source);
        assert_eq!(row["side"], side);
        assert_eq!(row["price"], price);
        assert_eq!(row["size"], "0.100000000000000000");
    }
    assert_eq!(market.route(path, "", source)?.1["status"], "ok");
    assert_eq!(market.route(path, "", source - 1)?.1["status"], "missing");
    assert_eq!(market.route(path, "limit=2", NOW)?.0, 400);
    Ok(())
}

#[test]
fn amm_snapshot_quotes_exact_base_in_both_directions() -> Result<()> {
    let pool = amm::Pool::new(2_500_000, NOW)?;
    let size = Dec::parse("10")?;
    let (bid, ask) = pool.quote(size)?;
    assert_eq!(bid.view()["gross_price"], "2475.24752470");
    assert_eq!(bid.view()["price"], "2467.89508590");
    assert_eq!(ask.view()["gross_price"], "2525.25252530");
    assert_eq!(ask.view()["price"], "2532.85107850");
    let (_, exhausted) = pool.quote(Dec::parse("1000")?)?;
    assert_eq!(
        exhausted.view(),
        json!({"status":"insufficient_depth", "available_size":"999.99999999"})
    );
    assert!(amm::Pool::new(0, NOW).is_err());
    Ok(())
}

#[test]
fn eth_market_exposes_pool_history_and_marginal_depth() -> Result<()> {
    let market = mock()?;
    let path = "/api/markets/ETH-USDC";
    let (_, book) = market.route(&format!("{path}/venues/mock-amm/book"), "", NOW)?;
    let (_, quotes) = market.route(&format!("{path}/quotes"), "size=0.1&window=5m", NOW)?;
    let (_, depth) = market.route(&format!("{path}/depth"), "", NOW)?;
    assert_eq!(quotes["reference_mid"], depth["reference_mid"]);
    assert_eq!(quotes["reference_mid"]["venue"], "mock-amm");
    assert_eq!(
        quotes["venues"][0]["points"].as_array().map(Vec::len),
        Some(5)
    );
    assert_eq!(
        quotes["venues"][0]["points"][4]["bid"],
        book["quotes"][1]["bid"]
    );
    assert_eq!(
        quotes["venues"][0]["points"][4]["ask"],
        book["quotes"][1]["ask"]
    );
    assert_eq!(quotes["venues"][1]["points"][0]["ask"]["status"], "ok");
    assert_eq!(quotes["ranking"].as_array().map(Vec::len), Some(4));
    assert_eq!(depth["venues"][0]["source_time_ms"], book["source_time_ms"]);
    assert_eq!(depth["venues"][0]["bids"][4]["cumulative_size"], "100");
    assert!(
        depth["venues"][0]["bids"][4]["offset_bps"]
            .as_str()
            .is_some_and(|offset| offset.starts_with('-'))
    );
    assert!(
        depth["venues"][0]["asks"][4]["offset_bps"]
            .as_str()
            .is_some_and(|offset| !offset.starts_with('-'))
    );
    assert_eq!(depth["venues"][1]["status"], "not_supported");
    assert_eq!(depth["venues"][1]["asks"], json!([]));
    let (_, v3_book) = market.route(&format!("{path}/venues/mock-v3/book"), "", NOW)?;
    assert_eq!(v3_book["curve"], "concentrated_liquidity");
    assert_eq!(quotes["venues"][3]["venue"], "mock-v3");
    assert_eq!(
        quotes["venues"][3]["points"][4]["bid"],
        v3_book["quotes"][1]["bid"]
    );
    assert_eq!(
        quotes["venues"][3]["points"][4]["ask"],
        v3_book["quotes"][1]["ask"]
    );
    // Independent rational integration of the fixture's liquidity ranges.
    // 500 WETH crosses an initialized tick in each direction.
    let (_, crossing) = market.route(&format!("{path}/quotes"), "size=500&window=5m", NOW)?;
    assert_eq!(
        crossing["venues"][3]["points"][4]["bid"],
        json!({
            "status": "ok", "price": "2474.93390016", "gross_price": "2482.32112602"
        })
    );
    assert_eq!(
        crossing["venues"][3]["points"][4]["ask"],
        json!({
            "status": "ok", "price": "2524.18371934", "gross_price": "2516.61116818"
        })
    );
    let (status, tiny) =
        market.route(&format!("{path}/quotes"), "size=0.00000001&window=5m", NOW)?;
    assert_eq!(status, 200);
    for venue in [0, 3] {
        assert_eq!(tiny["venues"][venue]["points"][4]["bid"]["status"], "ok");
        assert_eq!(tiny["venues"][venue]["points"][4]["ask"]["status"], "ok");
    }
    let (_, exhausted) = market.route(&format!("{path}/quotes"), "size=10000&window=5m", NOW)?;
    assert_eq!(
        exhausted["venues"][3]["points"][4]["ask"]["status"],
        "insufficient_depth"
    );
    assert_eq!(
        exhausted["venues"][3]["points"][4]["bid"]["status"],
        "insufficient_depth"
    );
    assert_eq!(depth["venues"][3]["venue"], "mock-v3");
    assert_eq!(depth["venues"][3]["bids"].as_array().map(Vec::len), Some(2));
    assert_eq!(depth["venues"][3]["asks"].as_array().map(Vec::len), Some(2));
    for (resource, query) in [("candles", "interval=1h"), ("trades", ""), ("stats", "")] {
        let (code, response) =
            market.route(&format!("{path}/venues/mock-amm/{resource}"), query, NOW)?;
        assert_eq!(code, 200);
        assert_eq!(response["status"], "not_supported");
    }
    Ok(())
}

#[test]
fn pamm_quote_history_preserves_exact_sizes_and_synthetic_source_times() -> Result<()> {
    let market = mock()?;
    let path = "/api/markets/ETH-USDC/quotes";
    let query = "size=0.100&window=24h";
    let (_, quotes) = market.route(path, query, NOW)?;
    let latest = NOW / MINUTE * MINUTE;
    assert_eq!(quotes, market.route(path, query, NOW + 1000)?.1);
    let series = &quotes["venues"][1];
    let points = series["points"].as_array().ok_or("missing pAMM points")?;
    assert_eq!(series["venue"], "mock-pamm-a");
    assert_eq!(points.len(), 1440);
    assert_eq!(points[0]["source_time_ms"], latest - 1439 * MINUTE);
    let point = &points[1439];
    assert_eq!(point["source_time_ms"], latest);
    assert_eq!(point["sample_time_ms"], latest);
    assert_eq!(point["time_basis"], "synthetic_quote");
    let shift = (latest / MINUTE).rem_euclid(61) * 10;
    let cents = Dec::parse("100")?;
    for (side, price_cents) in [("bid", 249_700), ("ask", 250_300)] {
        let expected =
            Dec::parse(&(price_cents + shift).to_string())?.div_round(&cents, -2, ROUND)?;
        assert_eq!(
            point[side],
            json!({"status": "ok", "price": text(expected)})
        );
    }
    let (_, other_size) = market.route(path, "size=0.10000001&window=5m", NOW)?;
    for venue in [1, 2] {
        let points = other_size["venues"][venue]["points"]
            .as_array()
            .ok_or("missing points")?;
        assert_eq!(points.len(), 5);
        for point in points {
            assert_eq!(point["bid"], json!({"status":"not_supported"}));
            assert_eq!(point["ask"], json!({"status":"not_supported"}));
            assert!(point.get("source_time_ms").is_none());
        }
    }
    let (_, large) = market.route(path, "size=100&window=5m", NOW)?;
    assert_eq!(large["venues"][1]["points"][4]["bid"]["status"], "ok");
    assert_eq!(
        large["venues"][2]["points"][4]["bid"]["status"],
        "not_supported"
    );
    assert_eq!(large["ranking"].as_array().map(Vec::len), Some(3));
    Ok(())
}

#[test]
fn spot_polling_cannot_shadow_a_recorded_pair() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("live-sources.toml");
    std::fs::write(
        &config,
        include_str!("../../../../config/live-sources.toml").replacen(
            "real = false",
            "real = true",
            1,
        ),
    )?;
    let sources = recordings::Sources::load(Some(&config))?;
    let recorded = recordings::pairs::RecordedMarkets::new(dir.path(), &sources)?;
    assert!(recorded.is_some());
    assert!(reject_overlap(recorded.as_ref(), "SOL-USD,BTC-USD").is_err());
    assert!(reject_overlap(None, "BTC-USD").is_ok());
    assert!(reject_overlap(recorded.as_ref(), "XRP-USD").is_ok());
    Ok(())
}
