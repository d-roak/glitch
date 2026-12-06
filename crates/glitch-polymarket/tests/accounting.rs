#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_polymarket::{
    Book, Decimal, Error, Level, Market, MarketSpec, QuoteTime, complete_set, estimate_buy,
    fee_for, threshold_dominance,
};

fn d(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn spec() -> MarketSpec {
    MarketSpec {
        asset: "BTC".into(),
        condition_id: format!("0x{}", "a".repeat(64)),
        up_token: "1".into(),
        down_token: "2".into(),
        start_ms: 0,
        end_ms: 300_000,
        strike: d("100"),
        oracle: "chainlink_twap60".into(),
        twap_seconds: 60,
        rule_hash: "b".repeat(64),
        tick_size: d("0.01"),
        min_shares: d("1"),
        fee_rate: d("0.07"),
        fee_exponent: 1,
        up_inclusive: true,
    }
}

fn book(market: &Market, token: &str, timestamp: u64, asks: &[(&str, &str)]) -> Book {
    Book::new(
        market.spec().condition_id.clone(),
        token.into(),
        timestamp,
        timestamp,
        vec![],
        asks.iter()
            .map(|(price, size)| Level::new(d(price), d(size)).unwrap())
            .collect(),
    )
    .unwrap()
}

const NOW: QuoteTime = QuoteTime {
    now_ms: 10_000,
    max_age_ms: 2_000,
};

#[test]
fn walks_depth_and_reserves_per_level_fees_and_notional() {
    let market = Market::new(spec()).unwrap();
    let up = book(
        &market,
        "1",
        10_000,
        &[("0.40", "1.00000001"), ("0.45", "4")],
    );
    let result = estimate_buy(&market, &up, d("5"), NOW).unwrap();
    assert_eq!(result.notional.to_string(), "2.200001");
    assert_eq!(result.fee.to_string(), "0.08611");
    assert_eq!(result.total_cost.to_string(), "2.286111");
    assert_eq!(result.limit_price.to_string(), "0.45");
    assert_eq!(
        fee_for(&market, d("1E-18"), d("0.4")).unwrap().to_string(),
        "0.00001"
    );
}

#[test]
fn rejects_stale_future_wrong_token_off_tick_and_thin_books() {
    let market = Market::new(spec()).unwrap();
    for (token, timestamp, price, size, error) in [
        ("1", 7_999, "0.4", "5", Error::Timing),
        ("1", 10_001, "0.4", "5", Error::Timing),
        ("3", 10_000, "0.4", "5", Error::Identity),
        ("1", 10_000, "0.401", "5", Error::Tick),
        ("1", 10_000, "0.4", "4.99", Error::Depth),
    ] {
        let quote = book(&market, token, timestamp, &[(price, size)]);
        assert_eq!(estimate_buy(&market, &quote, d("5"), NOW), Err(error));
    }
}

#[test]
fn complete_set_requires_two_distinct_outcomes_and_reserves_buffer_after_fees() {
    let market = Market::new(spec()).unwrap();
    let up = book(&market, "1", 10_000, &[("0.40", "5")]);
    let down = book(&market, "2", 10_000, &[("0.50", "5")]);
    let plan = complete_set(&market, &up, &down, d("5"), d("0.01"), NOW)
        .unwrap()
        .unwrap();
    assert_eq!(plan.net_floor.to_string(), "0.328500");
    assert!(!plan.live_eligible() && !plan.atomic());
    assert_eq!(
        complete_set(&market, &up, &down, d("5"), d("0.07"), NOW),
        Ok(None)
    );
    assert_eq!(
        complete_set(&market, &up, &up, d("5"), d("0.01"), NOW),
        Err(Error::Identity)
    );
}

#[test]
fn threshold_dominance_rejects_mismatched_ties() {
    let low = Market::new(spec()).unwrap();
    let mut high = spec();
    high.condition_id = format!("0x{}", "c".repeat(64));
    high.up_token = "3".into();
    high.down_token = "4".into();
    high.strike = d("200");
    let up = book(&low, "1", 10_000, &[("0.40", "5")]);
    let down = book(
        &Market::new(high.clone()).unwrap(),
        "4",
        10_000,
        &[("0.50", "5")],
    );
    assert!(
        threshold_dominance(
            (&low, &up),
            (&Market::new(high.clone()).unwrap(), &down),
            d("5"),
            d("0.01"),
            NOW
        )
        .unwrap()
        .is_some()
    );
    high.up_inclusive = false;
    assert_eq!(
        threshold_dominance(
            (&low, &up),
            (&Market::new(high).unwrap(), &down),
            d("5"),
            d("0.01"),
            NOW
        ),
        Err(Error::Rules)
    );
}

#[test]
fn portfolio_reserves_cash_and_requires_fresh_strengthening_edge() {
    use glitch_polymarket::{PaperPortfolio, ProbabilityBounds, Side, incremental_entry};

    let market = Market::new(spec()).unwrap();
    let bounds = |now, lower| {
        ProbabilityBounds::new(
            market.spec().condition_id.clone(),
            market.spec().rule_hash.clone(),
            now,
            d(lower),
            d("0.90"),
        )
        .unwrap()
    };
    let decide = |portfolio: &PaperPortfolio, now, lower| {
        let quote = book(&market, "1", now, &[("0.50", "5")]);
        incremental_entry(
            &market,
            &quote,
            &bounds(now, lower),
            portfolio,
            Side::Up,
            now,
        )
        .unwrap()
    };
    let empty = PaperPortfolio::new(d("6"), vec![], false).unwrap();
    let (one, buy) = decide(&empty, 10_000, "0.61");
    assert!(buy.is_some());
    assert_eq!(one.spent().to_string(), "2.587500");
    assert!(decide(&one, 69_999, "0.65").1.is_none());
    assert!(decide(&one, 70_000, "0.61").1.is_none());
    let (two, buy) = decide(&one, 70_000, "0.65");
    assert!(buy.is_some());
    assert_eq!(two.spent().to_string(), "5.175000");
    assert!(decide(&two, 130_000, "0.69").1.is_none());
    assert!(PaperPortfolio::new(d("5"), two.entries().to_vec(), false).is_err());
    let pending = PaperPortfolio::new(d("6"), vec![], true).unwrap();
    assert!(decide(&pending, 10_000, "0.65").1.is_none());
    let quote = book(&market, "1", 20_000, &[("0.50", "5")]);
    assert!(matches!(
        incremental_entry(
            &market,
            &quote,
            &bounds(10_000, "0.65"),
            &empty,
            Side::Up,
            20_000
        ),
        Err(Error::Timing)
    ));
}

#[test]
fn rejects_invalid_payoff_identity_and_book_structure() {
    let mut invalid = spec();
    invalid.oracle = "binance_candle".into();
    assert!(matches!(Market::new(invalid), Err(Error::Rules)));
    let mut invalid = spec();
    invalid.down_token = "01".into();
    assert!(matches!(Market::new(invalid), Err(Error::Identity)));
    let mut invalid = spec();
    invalid.fee_exponent = 5;
    assert!(matches!(Market::new(invalid), Err(Error::Rules)));

    let market = Market::new(spec()).unwrap();
    let level = Level::new(d("0.4"), d("5")).unwrap();
    for (bids, asks) in [(vec![level], vec![level]), (vec![], vec![level, level])] {
        assert!(matches!(
            Book::new(
                market.spec().condition_id.clone(),
                "1".into(),
                100,
                100,
                bids,
                asks
            ),
            Err(Error::Book)
        ));
    }
    assert!(matches!(Level::new(d("NaN"), d("5")), Err(Error::Decimal)));
    assert!(matches!(
        estimate_buy(
            &market,
            &book(&market, "1", 10_000, &[("0.40", "5")]),
            d("1.001"),
            NOW
        ),
        Err(Error::OrderSize)
    ));
}

#[test]
fn cost_grid_matches_golden_fee_curve_at_every_cent() {
    use glitch_polymarket::{CostGrid, CostRole};

    let mut previous = vec![d("0"); 99];
    for (rate, rate_bps, examples) in [
        ("0.01", 100usize, ["0.05048", "0.50250", "0.95048"]),
        ("0.05", 500, ["0.05238", "0.51250", "0.95238"]),
        ("0.07", 700, ["0.05333", "0.51750", "0.95333"]),
    ] {
        let market = Market::new(MarketSpec {
            fee_rate: d(rate),
            ..spec()
        })
        .unwrap();
        let grid = CostGrid::new(
            &market,
            rate,
            vec![60_000, 300_000],
            d("0.005"),
            d("0"),
            CostRole::Taker,
        )
        .unwrap();
        let report = grid.evaluate();
        assert_eq!(report.regime_tag, rate);
        let rows = report.rows;
        assert_eq!(rows.len(), 198);
        for (expiry, band) in [60_000, 300_000].into_iter().zip(rows.as_chunks::<99>().0) {
            for (index, row) in band.iter().enumerate() {
                let metrics = row.outcome.as_ref().unwrap();
                let cents = index + 1;
                let units = (rate_bps * cents * (100 - cents)).div_ceil(1000);
                assert_eq!(row.price, d(&format!("0.{cents:02}")));
                assert_eq!(metrics.fee_per_share, d(&format!("{units}e-5")));
                assert_eq!(
                    metrics.fee_per_share,
                    fee_for(&market, d("1"), row.price).unwrap()
                );
                assert_eq!(
                    metrics.minimum_calibration_edge,
                    d(&format!("{}e-5", units + 500))
                );
                assert_eq!(row.expiry_ms, expiry);
                assert!(metrics.break_even >= previous[index]);
                previous[index] = metrics.break_even;
            }
            for (index, expected) in [4, 49, 94].into_iter().zip(examples) {
                assert_eq!(
                    band[index].outcome.as_ref().unwrap().break_even,
                    d(expected)
                );
            }
        }
    }
}

#[test]
fn cost_grid_rejects_missing_tag_and_bad_assumptions() {
    use glitch_polymarket::{CostGrid, CostRole};

    let market = Market::new(spec()).unwrap();
    let maker = |charge| CostRole::MakerAssumption {
        fee_per_share: d("0"),
        adverse_selection: charge,
    };
    let grid = |tag, expiry, role| CostGrid::new(&market, tag, expiry, d("0.005"), d("0.01"), role);
    assert!(grid(" ", vec![1], CostRole::Taker).is_err());
    assert!(grid("fixture", vec![2, 1], CostRole::Taker).is_err());
    assert!(grid("fixture", vec![1, 1], CostRole::Taker).is_err());
    assert!(grid("fixture", vec![300_001], CostRole::Taker).is_err());
    assert!(grid("fixture", vec![1], maker(d("-0.01"))).is_err());
    assert!(grid("fixture", vec![1], maker(d("1.01"))).is_err());
    let grid = grid("fixture", vec![1], maker(d("0.02"))).unwrap();
    let report = grid.evaluate();
    let last = report.rows.last().unwrap();
    let metrics = last.outcome.as_ref().unwrap();
    assert_eq!(last.role, maker(d("0.02")));
    assert_eq!(last.role.label(), "assumption");
    assert_eq!(metrics.break_even, d("1.02"));
    assert!(!metrics.positive_edge_possible);
}

#[test]
fn depth_net_edge_matches_paper_entry_for_both_sides() {
    use glitch_polymarket::{
        PaperPortfolio, ProbabilityBounds, Side, incremental_entry, net_buy_edge,
    };

    let market = Market::new(spec()).unwrap();
    let bounds = ProbabilityBounds::new(
        market.spec().condition_id.clone(),
        market.spec().rule_hash.clone(),
        NOW.now_ms,
        d("0.65"),
        d("0.70"),
    )
    .unwrap();
    for (side, expected) in [(Side::Up, "0.1927778"), (Side::Down, "-0.1572222")] {
        let quote = book(
            &market,
            market.token_for(side),
            NOW.now_ms,
            &[("0.40", "1.00000001"), ("0.45", "4")],
        );
        let edge = net_buy_edge(&market, &quote, &bounds, side, d("5"), d("0"), NOW).unwrap();
        assert_eq!(edge, d(expected));
        assert_eq!(
            net_buy_edge(&market, &quote, &bounds, side, d("5"), d("0.01"), NOW).unwrap(),
            d(if side == Side::Up {
                "0.1827778"
            } else {
                "-0.1672222"
            })
        );
        let empty = PaperPortfolio::new(d("10"), vec![], false).unwrap();
        let (updated, _) =
            incremental_entry(&market, &quote, &bounds, &empty, side, NOW.now_ms).unwrap();
        if side == Side::Up {
            assert_eq!(updated.entries()[0].net_edge(), Some(edge));
        } else {
            assert!(updated.entries().is_empty());
        }
    }
}
