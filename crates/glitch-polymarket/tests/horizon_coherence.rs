#![allow(clippy::unwrap_used)]

use glitch_polymarket::{Decimal, Error, Market, MarketSpec, ProbabilityBounds, horizon_coherence};

const CLOSE: u64 = 14_400_000;
const NOW: u64 = CLOSE - 120_000;

fn d(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn spec(duration: u64, identity: u8, strike: &str) -> MarketSpec {
    MarketSpec {
        asset: "BTC".into(),
        condition_id: format!("0x{identity:064x}"),
        up_token: (identity * 2).to_string(),
        down_token: (identity * 2 + 1).to_string(),
        start_ms: CLOSE - duration,
        end_ms: CLOSE,
        strike: d(strike),
        oracle: "chainlink_twap60".into(),
        twap_seconds: 60,
        rule_hash: format!("{duration:064x}"),
        tick_size: d("0.01"),
        min_shares: d("1"),
        fee_rate: d("0.07"),
        fee_exponent: 1,
        up_inclusive: true,
    }
}

fn bounds(market: &Market, time: u64, low: &str, high: &str) -> ProbabilityBounds {
    ProbabilityBounds::new(
        market.spec().condition_id.clone(),
        market.spec().rule_hash.clone(),
        time,
        d(low),
        d(high),
    )
    .unwrap()
}

#[test]
fn measures_minimum_reversal_and_uses_a_strict_decimal_cost_boundary() {
    let short = Market::new(spec(300_000, 1, "100")).unwrap();
    let medium = Market::new(spec(900_000, 2, "101")).unwrap();
    let long = Market::new(spec(14_400_000, 3, "100")).unwrap();
    let a = (&short, &bounds(&short, NOW, "0.3", "0.4"));
    let b = (&medium, &bounds(&medium, NOW, "0.45", "0.5"));
    let c = (&long, &bounds(&long, NOW, "0.2", "0.25"));
    for (left, right) in [(a, b), (b, a), (a, c), (c, a)] {
        let diagnostic = horizon_coherence(left, right, d("0.05")).unwrap();
        assert_eq!(diagnostic.gap, d("0.05"));
        assert!(!diagnostic.exceeds_cost);
        assert!(
            horizon_coherence(left, right, d("0.049999999999999999"))
                .unwrap()
                .exceeds_cost
        );
    }
    let overlapping = bounds(&medium, NOW, "0.39", "0.5");
    assert_eq!(
        horizon_coherence(a, (&medium, &overlapping), d("0"))
            .unwrap()
            .gap,
        d("0")
    );
}

#[test]
fn rejects_incompatible_payoffs_and_unbound_or_asynchronous_bounds() {
    let short = Market::new(spec(300_000, 1, "100")).unwrap();
    let a = (&short, &bounds(&short, NOW, "0.3", "0.4"));
    let base = spec(900_000, 2, "101");
    let mut different_close = base.clone();
    different_close.end_ms += 1;
    different_close.start_ms += 1;
    let mut different_asset = base.clone();
    different_asset.asset = "ETH".into();
    let mut different_tie = base.clone();
    different_tie.up_inclusive = false;
    let mut hourly = spec(3_600_000, 4, "101");
    hourly.oracle = "binance_candle".into();
    hourly.twap_seconds = 0;
    for spec in [different_close, different_asset, different_tie, hourly] {
        let other = Market::new(spec).unwrap();
        assert_eq!(
            horizon_coherence(a, (&other, &bounds(&other, NOW, "0.4", "0.5")), d("0")),
            Err(Error::Rules)
        );
    }

    let medium = Market::new(base).unwrap();
    let stale = bounds(&medium, NOW - 1, "0.4", "0.5");
    assert_eq!(
        horizon_coherence(a, (&medium, &stale), d("0")),
        Err(Error::Timing)
    );
    let wrong = bounds(&short, NOW, "0.4", "0.5");
    assert_eq!(
        horizon_coherence(a, (&medium, &wrong), d("0")),
        Err(Error::Identity)
    );
    let b = (&medium, &bounds(&medium, NOW, "0.4", "0.5"));
    assert_eq!(horizon_coherence(a, b, d("1.01")), Err(Error::Buffer));
}

mod archived_books {
    use super::*;
    use glitch_polymarket::{Book, DatedHorizonBooks, Level, QuoteTime, horizon_book_coherence};

    fn ask(market: &Market, up: bool, time: u64, price: &str, size: &str) -> Book {
        let spec = market.spec();
        Book::new(
            spec.condition_id.clone(),
            if up {
                spec.up_token.clone()
            } else {
                spec.down_token.clone()
            },
            time,
            time + 1,
            vec![],
            vec![Level::new(d(price), d(size)).unwrap()],
        )
        .unwrap()
    }

    fn dated<'a>(market: &'a Market, up: &'a Book, down: &'a Book) -> DatedHorizonBooks<'a> {
        DatedHorizonBooks {
            market,
            up,
            down,
            fee_evidence_id: "fixture:dated-fees",
            fee_from_ms: NOW - 10,
            fee_until_ms: NOW + 10,
        }
    }

    #[test]
    fn uses_depth_fees_and_exact_cost_threshold() {
        let short = Market::new(spec(300_000, 1, "100")).unwrap();
        let medium = Market::new(spec(900_000, 2, "101")).unwrap();
        let a_up = Book::new(
            short.spec().condition_id.clone(),
            short.spec().up_token.clone(),
            NOW,
            NOW + 1,
            vec![],
            vec![
                Level::new(d("0.3"), d("2")).unwrap(),
                Level::new(d("0.4"), d("3")).unwrap(),
            ],
        )
        .unwrap();
        let a_down = ask(&short, false, NOW, "0.65", "5");
        let b_up = ask(&medium, true, NOW, "0.65", "5");
        let b_down = ask(&medium, false, NOW, "0.4", "5");
        let a = dated(&short, &a_up, &a_down);
        let b = dated(&medium, &b_up, &b_down);
        let time = QuoteTime {
            now_ms: NOW + 1,
            max_age_ms: 1,
        };

        let result = horizon_book_coherence(a, b, d("5"), time, d("0.20724")).unwrap();
        assert_eq!(result.left_up.fee, d("0.0798"));
        assert_eq!(result.left_up.notional, d("1.8"));
        assert_eq!(result.right_down.fee, d("0.084"));
        assert_eq!(result.diagnostic.gap, d("0.20724"));
        assert!(!result.diagnostic.exceeds_cost);
        assert!(
            horizon_book_coherence(b, a, d("5"), time, d("0.207239"))
                .unwrap()
                .diagnostic
                .exceeds_cost
        );
        assert_eq!(result.label, "same_close_book_diagnostic");
        assert_eq!(result.source_ms, NOW);
        assert_eq!(result.decision_ms, NOW + 1);
        assert_eq!(result.fee_evidence_ids, ["fixture:dated-fees"; 2]);
    }

    #[test]
    fn compares_a_synchronized_twap_point_to_the_fee_adjusted_interval() {
        use glitch_polymarket::{TwapForecast, TwapForecastSource, horizon_model_book_gap};

        let market = Market::new(spec(900_000, 2, "101")).unwrap();
        let up = ask(&market, true, NOW, "0.65", "5");
        let down = ask(&market, false, NOW, "0.4", "5");
        let books = dated(&market, &up, &down);
        let time = QuoteTime {
            now_ms: NOW + 1,
            max_age_ms: 1,
        };
        let forecast = TwapForecast {
            market: &market,
            source: TwapForecastSource::Synthetic,
            as_of_ms: NOW,
            available_ms: NOW + 1,
            probability: d("0.5"),
        };
        for (probability, gap) in [("0.5", "0.0832"), ("0.6", "0"), ("0.7", "0.034074")] {
            let forecast = TwapForecast {
                probability: d(probability),
                ..forecast
            };
            let result = horizon_model_book_gap(books, forecast, d("5"), time, d(gap)).unwrap();
            assert_eq!(result.label, "twap_model_book_diagnostic");
            assert_eq!(result.forecast.source, TwapForecastSource::Synthetic);
            assert_eq!(result.fee_evidence_id, "fixture:dated-fees");
            assert_eq!(result.book_lower, d("0.5832"));
            assert_eq!(result.book_upper, d("0.665926"));
            assert_eq!(result.up.fee, d("0.07963"));
            assert_eq!(result.down.fee, d("0.084"));
            assert_eq!(result.diagnostic.gap, d(gap));
            assert!(!result.diagnostic.exceeds_cost);
        }
        let result =
            horizon_model_book_gap(books, forecast, d("5"), time, d("0.083199999999999999"))
                .unwrap();
        assert!(result.diagnostic.exceeds_cost);
    }

    #[test]
    fn rejects_mismatched_payoffs_and_unavailable_forecasts() {
        use glitch_polymarket::{TwapForecast, TwapForecastSource, horizon_model_book_gap};

        let original = spec(900_000, 2, "101");
        let market = Market::new(original.clone()).unwrap();
        let up = ask(&market, true, NOW, "0.65", "5");
        let down = ask(&market, false, NOW, "0.4", "5");
        let books = dated(&market, &up, &down);
        let time = QuoteTime {
            now_ms: NOW + 1,
            max_age_ms: 1,
        };
        let forecast = TwapForecast {
            market: &market,
            source: TwapForecastSource::CallerVerifiedChainlink,
            as_of_ms: NOW,
            available_ms: NOW,
            probability: d("0.5"),
        };
        let mut strike = original.clone();
        strike.strike = d("102");
        let mut window = original.clone();
        window.start_ms += 1;
        window.end_ms += 1;
        let mut wrong_condition = original.clone();
        wrong_condition.condition_id = format!("0x{:064x}", 19);
        let mut wrong_rule = original;
        wrong_rule.rule_hash = format!("{:064x}", 19);
        for (invalid, error) in [
            (strike, Error::Rules),
            (window, Error::Rules),
            (wrong_condition, Error::Identity),
            (wrong_rule, Error::Identity),
        ] {
            let other = Market::new(invalid).unwrap();
            assert_eq!(
                horizon_model_book_gap(
                    books,
                    TwapForecast {
                        market: &other,
                        ..forecast
                    },
                    d("5"),
                    time,
                    d("0")
                )
                .unwrap_err(),
                error,
            );
        }
        for (invalid, error) in [
            (
                TwapForecast {
                    as_of_ms: NOW - 1,
                    ..forecast
                },
                Error::Timing,
            ),
            (
                TwapForecast {
                    available_ms: NOW - 1,
                    ..forecast
                },
                Error::Timing,
            ),
            (
                TwapForecast {
                    available_ms: NOW + 2,
                    ..forecast
                },
                Error::Timing,
            ),
            (
                TwapForecast {
                    probability: d("1.01"),
                    ..forecast
                },
                Error::Probability,
            ),
        ] {
            assert_eq!(
                horizon_model_book_gap(books, invalid, d("5"), time, d("0")).unwrap_err(),
                error,
            );
        }
    }

    #[test]
    fn rejects_thin_future_misbound_and_out_of_regime_books() {
        let short = Market::new(spec(300_000, 1, "100")).unwrap();
        let medium = Market::new(spec(900_000, 2, "101")).unwrap();
        let a_up = ask(&short, true, NOW, "0.4", "5");
        let a_down = ask(&short, false, NOW, "0.65", "5");
        let b_up = ask(&medium, true, NOW, "0.65", "5");
        let thin = ask(&medium, false, NOW, "0.4", "4");
        let future = ask(&medium, false, NOW + 1, "0.4", "5");
        let stale = ask(&medium, false, NOW - 1, "0.4", "5");
        let b_down = ask(&medium, false, NOW, "0.4", "5");
        let crossed = ask(&medium, true, NOW, "0.4", "5");
        let a = dated(&short, &a_up, &a_down);
        let b = dated(&medium, &b_up, &b_down);
        let time = QuoteTime {
            now_ms: NOW + 1,
            max_age_ms: 2,
        };
        for (invalid, error) in [
            (dated(&medium, &b_up, &thin), Error::Depth),
            (dated(&medium, &b_up, &future), Error::Timing),
            (dated(&medium, &b_up, &stale), Error::Timing),
            (dated(&medium, &b_down, &b_up), Error::Identity),
            (dated(&medium, &crossed, &b_down), Error::Probability),
            (
                DatedHorizonBooks {
                    fee_until_ms: NOW + 1,
                    ..b
                },
                Error::Timing,
            ),
            (
                DatedHorizonBooks {
                    fee_from_ms: NOW + 1,
                    ..b
                },
                Error::Timing,
            ),
            (
                DatedHorizonBooks {
                    fee_evidence_id: "",
                    ..b
                },
                Error::Rules,
            ),
        ] {
            assert_eq!(
                horizon_book_coherence(a, invalid, d("5"), time, d("0")).unwrap_err(),
                error
            );
        }
    }
}
