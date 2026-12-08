#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_engine::contract::{
    CostModel, EngineSpec, Event as SharedEvent, FundingPolicy, TerminalPolicy, check_conformance,
    run,
};
use glitch_num::Dec;
use glitch_polymarket::binary_book::{Event, EventData};
use glitch_polymarket::shared_binary::{BinaryBook, FixtureFeed, Signal};
use glitch_polymarket::{
    Book, Decimal, Level, Market, MarketSpec, QuoteTime, Side, estimate_buy, fee_for,
};

fn d(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn dec(value: &str) -> Dec {
    Dec::parse(value).unwrap()
}

fn spec() -> EngineSpec {
    EngineSpec {
        engine: "binary_book_v1".into(),
        costs: CostModel {
            fee_bps_taker: None,
            slippage_bps: dec("0"),
            funding_policy: FundingPolicy::CreditAndDebit,
            taker_delay_ms: 50,
            regime_tag: Some("fixture".into()),
        },
        terminal_policy: TerminalPolicy::LeaveOpenCensored,
        reconciliation_tolerance: dec("0"),
        seed: None,
    }
}

fn market(rate: &str) -> Market {
    Market::new(MarketSpec {
        asset: "BTC".into(),
        condition_id: format!("0x{}", "a".repeat(64)),
        up_token: "1".into(),
        down_token: "2".into(),
        start_ms: 1000,
        end_ms: 301000,
        strike: d("100"),
        oracle: "chainlink_twap60".into(),
        twap_seconds: 60,
        rule_hash: "b".repeat(64),
        tick_size: d("0.01"),
        min_shares: d("1"),
        fee_rate: d(rate),
        fee_exponent: 1,
        up_inclusive: true,
    })
    .unwrap()
}

fn book(market: &Market, time: u64, ask: &str, size: &str) -> Book {
    Book::new(
        market.spec().condition_id.clone(),
        "1".into(),
        time,
        time,
        vec![Level::new(d("0.4"), d("5")).unwrap()],
        vec![Level::new(d(ask), d(size)).unwrap()],
    )
    .unwrap()
}

fn inputs(rate: &str, visible: u64, release: u64) -> (FixtureFeed, Vec<Signal>) {
    let market = market(rate);
    let book = |time, qty| Event {
        received_ms: time,
        data: EventData::Book(book(&market, time, "0.95", qty)),
    };
    let events = vec![
        ("fixture".into(), book(visible, "5")),
        ("fixture".into(), book(1150, "1")),
        (
            "fixture".into(),
            Event {
                received_ms: 301000,
                data: EventData::Settlement {
                    rule_hash: market.spec().rule_hash.clone(),
                    value: d("100"),
                },
            },
        ),
    ];
    let feed = FixtureFeed::new(market, "fixture".into(), events, release, 100, d("10")).unwrap();
    let signals = vec![Signal {
        as_of_ms: 1100,
        side: Side::Up,
        prob_up: d("1"),
        prob_lower: None,
    }];
    (feed, signals)
}

#[test]
fn shared_ledger_retains_delay_depth_fee_and_redemption() {
    for (rate, expected) in [("0.07", "0.00333"), ("0.05", "0.00238")] {
        // Use the fixture quote only when it was visible at the decision cutoff.
        let result =
            check_conformance(&BinaryBook, &spec(), || inputs(rate, 1100, 301100)).unwrap();
        let ledger = result.ledger();
        let fill = ledger
            .events
            .iter()
            .find_map(|event| match event {
                SharedEvent::Fill(fill) => Some(fill),
                _ => None,
            })
            .unwrap();
        assert_eq!(fill.time.decision_ms, 1100);
        assert_eq!(fill.time.effective_ms, 1150);
        assert!(fill.quantity.compare(&dec("1")).is_eq());
        let (feed, _) = inputs(rate, 1100, 301100);
        assert_eq!(
            fee_for(feed.market(), d("1"), d("0.95")).unwrap(),
            d(expected)
        );
        assert!(fill.fee.compare(&dec(expected)).is_eq());
        assert!(ledger.censored_positions.is_empty());
        assert!(ledger.events.iter().any(|event| matches!(
            event, SharedEvent::Settlement(item) if item.time.effective_ms == 301100
        )));
    }
    let (feed, signals) = inputs("0.07", 1101, 301100);
    let result = run(&BinaryBook, &spec(), &feed, &signals).unwrap();
    assert!(
        !result
            .ledger()
            .events
            .iter()
            .any(|event| matches!(event, SharedEvent::Fill(_)))
    );
}

#[test]
fn unsettled_cash_is_censored_and_mismatched_regime_is_rejected() {
    let (feed, signals) = inputs("0.07", 1100, 301099);
    let result = run(&BinaryBook, &spec(), &feed, &signals).unwrap();
    assert_eq!(result.ledger().censored_positions.len(), 1);
    let mut invalid = spec();
    invalid.costs.regime_tag = Some("other".into());
    assert!(run(&BinaryBook, &invalid, &feed, &signals).is_err());
}

#[test]
fn three_full_clips_match_buy_estimates_and_fourth_is_refused() {
    let market = market("0.07");
    let mut events = Vec::new();
    let mut signals = Vec::new();
    let mut estimated_cost = dec("0");
    for (index, ask) in ["0.9", "0.8", "0.7", "0.6"].into_iter().enumerate() {
        let time = 1100 + u64::try_from(index).unwrap() * 60_000;
        let quote = book(&market, time, ask, "5");
        if index < 3 {
            let estimate = estimate_buy(
                &market,
                &quote,
                d("5"),
                QuoteTime {
                    now_ms: time,
                    max_age_ms: 100,
                },
            )
            .unwrap();
            estimated_cost = estimated_cost
                .checked_add(&Dec::parse(&estimate.total_cost.to_string()).unwrap())
                .unwrap();
        }
        events.push((
            "fixture".into(),
            Event {
                received_ms: time,
                data: EventData::Book(quote),
            },
        ));
        signals.push(Signal {
            as_of_ms: time,
            side: Side::Up,
            prob_up: d("1"),
            prob_lower: None,
        });
    }
    let missing_outcome = FixtureFeed::new(
        market.clone(),
        "fixture".into(),
        events.clone(),
        301100,
        100,
        d("20"),
    )
    .unwrap();
    let unresolved = run(&BinaryBook, &spec(), &missing_outcome, &signals).unwrap();
    assert_eq!(unresolved.ledger().censored_positions.len(), 3);
    events.push((
        "fixture".into(),
        Event {
            received_ms: 301000,
            data: EventData::Settlement {
                rule_hash: market.spec().rule_hash.clone(),
                value: d("100"),
            },
        },
    ));
    let feed = FixtureFeed::new(market, "fixture".into(), events, 301100, 100, d("20")).unwrap();
    let result = run(&BinaryBook, &spec(), &feed, &signals).unwrap();
    let ledger = result.ledger();
    assert!(ledger.censored_positions.is_empty());
    assert_eq!(
        ledger
            .events
            .iter()
            .filter(|event| matches!(event, SharedEvent::Fill(_)))
            .count(),
        3
    );
    assert_eq!(
        ledger
            .events
            .iter()
            .filter(|event| matches!(event, SharedEvent::Rejection(_)))
            .count(),
        1
    );
    assert!(
        result
            .reconciliation()
            .ledger_change
            .checked_add(&estimated_cost)
            .unwrap()
            .compare(&dec("15"))
            .is_eq()
    );
}

#[test]
fn rejects_pooled_fixture_stream() {
    let market = market("0.07");
    let events = ["fixture", "other"]
        .into_iter()
        .enumerate()
        .map(|(index, regime)| {
            let time = 1100 + u64::try_from(index).unwrap();
            (
                regime.into(),
                Event {
                    received_ms: time,
                    data: EventData::Book(book(&market, time, "0.9", "5")),
                },
            )
        })
        .collect();
    assert!(FixtureFeed::new(market, "fixture".into(), events, 1300, 100, d("20")).is_err());
}
