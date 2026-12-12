#![allow(clippy::indexing_slicing)]

use num_bigint::BigUint;

use super::*;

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
fn http_without_market_sources_lists_only_rwa_markets() -> Result<()> {
    use crate::{Queue, Registry, http::Api};
    let api = Api {
        registry: Registry::parse(include_str!("../../../../config/data-feeds.toml"))?,
        root: std::path::PathBuf::new(),
        queue: Queue::new(rusqlite::Connection::open_in_memory()?)?,
        min_free_bytes: 0,
        markets: None,
        live_sources: None,
        news: None,
    };
    let get = "GET /api/markets HTTP/1.1\r\nHost: localhost";
    let (status, catalog) = api.respond(get, b"", "localhost");
    assert_eq!(status, 200);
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
    assert_eq!(api.respond(get, b"", "different-host").0, 403);
    let cross_origin = format!("{get}\r\nOrigin: https://other.example");
    assert_eq!(api.respond(&cross_origin, b"", "localhost").0, 403);
    let post = "POST /api/markets HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost";
    assert_eq!(api.respond(post, b"", "localhost").0, 405);
    Ok(())
}

#[test]
fn amm_snapshot_quotes_exact_base_in_both_directions() -> Result<()> {
    let pool = amm::Pool {
        base: BigUint::from(1_000u128 * 10u128.pow(18)),
        counter: BigUint::from(2_500_000u128 * 10u128.pow(6)),
    };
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
