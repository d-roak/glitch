#![allow(clippy::unwrap_used)]

use super::*;
use crate::{Level, MarketSpec, literal};
use proptest::prelude::*;

const END: u64 = 300_000;

fn market(tick: Decimal) -> Market {
    Market::new(MarketSpec {
        asset: "BTC".into(),
        condition_id: format!("0x{}", "a".repeat(64)),
        up_token: "1".into(),
        down_token: "2".into(),
        start_ms: 0,
        end_ms: END,
        strike: one(),
        oracle: "chainlink_twap60".into(),
        twap_seconds: 60,
        rule_hash: "b".repeat(64),
        tick_size: tick,
        min_shares: one(),
        fee_rate: zero(),
        fee_exponent: 1,
        up_inclusive: true,
    })
    .unwrap()
}

fn book(market: &Market, time: u64, bid: &str, ask: &str) -> Book {
    Book::new(
        market.spec().condition_id.clone(),
        market.spec().up_token.clone(),
        time,
        time,
        vec![Level::new(literal(bid), one()).unwrap()],
        vec![Level::new(literal(ask), one()).unwrap()],
    )
    .unwrap()
}

fn at(now_ms: u64) -> QuoteTime {
    QuoteTime {
        now_ms,
        max_age_ms: 100,
    }
}

fn model() -> QuoteModel {
    QuoteModel {
        fair_up: literal("0.5"),
        net_up: one(),
        gamma: one(),
        variance_per_minute: literal("0.01"),
        k: Decimal::from(100),
    }
}

#[test]
fn golden_quotes_use_remaining_minutes_and_current_tick() {
    let now = END - 60_000;
    for (tick, bid, ask, width) in [
        ("0.01", "0.47", "0.51", "0.04"),
        ("0.001", "0.475", "0.505", "0.030"),
    ] {
        let market = market(literal(tick));
        let book = book(&market, now, "0.40", "0.60");
        let quote = up_quotes(&market, &book, at(now), model()).unwrap();
        assert_eq!(quote.reservation, literal("0.49"));
        assert!(quote.intended_width > literal("0.0299"));
        assert!(quote.intended_width < literal("0.0300"));
        assert_eq!(quote.bid, Some(literal(bid)));
        assert_eq!(quote.ask, Some(literal(ask)));
        assert_eq!(quote.realized_width, Some(literal(width)));
        assert_eq!(quote, up_quotes(&market, &book, at(now), model()).unwrap());
    }

    let later = END - 30_000;
    let market = market(literal("0.01"));
    let later_quote = up_quotes(
        &market,
        &book(&market, later, "0.4", "0.6"),
        at(later),
        model(),
    )
    .unwrap();
    assert_eq!(later_quote.reservation, literal("0.495"));
    assert!(later_quote.intended_width < literal("0.025"));
}

#[test]
fn stale_wrong_token_closed_and_invalid_inputs_are_rejected() {
    let market = market(literal("0.01"));
    let mut book = book(&market, 50, "0.4", "0.6");
    assert_eq!(
        up_quotes(&market, &book, at(151), model()),
        Err(Error::Timing)
    );
    assert_eq!(
        up_quotes(&market, &book, at(49), model()),
        Err(Error::Timing)
    );
    assert_eq!(
        up_quotes(&market, &book, at(END), model()),
        Err(Error::Timing)
    );
    book.token = market.spec().down_token.clone();
    assert_eq!(
        up_quotes(&market, &book, at(50), model()),
        Err(Error::Identity)
    );
    book.token = market.spec().up_token.clone();
    let invalid = QuoteModel {
        k: zero(),
        ..model()
    };
    assert!(up_quotes(&market, &book, at(50), invalid).is_err());
    let invalid = QuoteModel {
        fair_up: one(),
        ..model()
    };
    assert_eq!(
        up_quotes(&market, &book, at(50), invalid),
        Err(Error::Probability)
    );
}

#[test]
fn skips_a_passive_side_when_book_is_at_price_boundary() {
    let market = market(literal("0.01"));
    let high = QuoteModel {
        fair_up: literal("0.99"),
        net_up: zero(),
        ..model()
    };
    let low = QuoteModel {
        fair_up: literal("0.01"),
        net_up: zero(),
        ..model()
    };
    let cheap = book(&market, 10, "0.01", "0.02");
    let shifted = up_quotes(&market, &cheap, at(10), high).unwrap();
    assert_eq!(shifted.bid, Some(literal("0.01")));
    assert_eq!(shifted.ask, None);
    let expensive = book(&market, 10, "0.98", "0.99");
    let shifted = up_quotes(&market, &expensive, at(10), low).unwrap();
    assert_eq!(shifted.ask, Some(literal("0.99")));
    assert_eq!(shifted.bid, None);
}

proptest! {
    #[test]
    fn prices_stay_on_grid_and_passive(
        fair_cents in 1u32..100, net_up in -500i32..500, now in 0u64..END,
        best_bid in 1u32..99, gap in 1u32..99, fine in any::<bool>(),
    ) {
        let tick = literal(if fine { "0.001" } else { "0.01" });
        let market = market(tick);
        let mut arithmetic = context(60);
        let cents = |amount: u32| {
            let mut value = Decimal::from(amount);
            context(60).mul(&mut value, &literal("0.01"));
            value
        };
        let best_ask = cents((best_bid + gap).min(99));
        let best_bid = cents(best_bid);
        let book = book(&market, now, &best_bid.to_string(), &best_ask.to_string());
        let model = QuoteModel { fair_up: cents(fair_cents), net_up: Decimal::from(net_up), ..model() };
        let quote = up_quotes(&market, &book, at(now), model).unwrap();
        let mut ceiling = one();
        arithmetic.sub(&mut ceiling, &tick);
        if let Some(bid) = quote.bid {
            prop_assert!(bid >= tick && bid <= ceiling && bid < best_ask && aligned(bid, tick));
        }
        if let Some(ask) = quote.ask {
            prop_assert!(ask >= tick && ask <= ceiling && ask > best_bid && aligned(ask, tick));
        }
        if let (Some(bid), Some(ask)) = (quote.bid, quote.ask) {
            prop_assert!(bid < ask);
        }
    }
}
