#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use glitch_polymarket::binary_book::*;
use glitch_polymarket::{Book, Decimal, Level, Market, MarketSpec, Side, fee_for};

fn d(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn market(inclusive: bool) -> Market {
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
        fee_rate: d("0.25"),
        fee_exponent: 2,
        up_inclusive: inclusive,
    })
    .unwrap()
}

fn book(market: &Market, time: u64, ask: &str) -> Event {
    snapshot(market, time, time, &[(ask, "1")])
}

fn snapshot(market: &Market, source_ms: u64, time: u64, asks: &[(&str, &str)]) -> Event {
    Event {
        received_ms: time,
        data: EventData::Book(
            Book::new(
                market.spec().condition_id.clone(),
                "1".into(),
                source_ms,
                time,
                vec![Level::new(d("0.4"), d("1")).unwrap()],
                asks.iter()
                    .map(|(price, size)| Level::new(d(price), d(size)).unwrap())
                    .collect(),
            )
            .unwrap(),
        ),
    }
}

fn config() -> Config {
    Config {
        taker_delay_ms: 50,
        max_book_age_ms: 200,
        through_bps: vec![0, 10000],
        maker_fee_rate: d("0"),
    }
}

#[test]
fn locks_callback_to_receipt_cutoff_and_walks_remaining_depth() {
    let market = market(true);
    let events = [
        book(&market, 1100, "0.5"),
        snapshot(&market, 1099, 1101, &[("0.5", "1"), ("0.6", "0.5")]),
    ];
    let report = replay(
        &market,
        &config(),
        &events,
        &[1150, 1151],
        1200,
        |time, visible| {
            assert_eq!(visible.len(), if time == 1150 { 1 } else { 2 });
            Some(Order::Taker {
                side: Side::Up,
                limit: d("0.6"),
                shares: d("2"),
            })
        },
    )
    .unwrap();
    let trial = &report.trials[0];
    assert_eq!(trial.rows[0].fills.len(), 2);
    assert_eq!(trial.rows[0].fills[0].price, d("0.5"));
    assert_eq!(trial.rows[0].fills[0].shares, d("1"));
    assert_eq!(
        trial.rows[0].fills[0].fee,
        fee_for(&market, d("1"), d("0.5")).unwrap()
    );
    assert_eq!(trial.rows[0].fills[0].fee, d("0.01563"));
    assert_eq!(trial.rows[0].fills[1].price, d("0.6"));
    assert_eq!(trial.rows[0].fills[1].shares, d("0.5"));
    assert_eq!(trial.rows[0].fills[1].notional, d("0.3"));
    assert_eq!(trial.rows[0].fills[1].fee, d("0.00720"));
    assert!(trial.rows[1].fills.is_empty());
    assert_eq!(trial.unresolved, 1);
}

#[test]
fn maker_bounds_ignore_touches_and_receipt_ties() {
    let market = market(true);
    let trade = |time, price| Event {
        received_ms: time,
        data: EventData::SellTrade {
            side: Side::Up,
            source_ms: time,
            price: d(price),
            shares: d("1"),
        },
    };
    let events = [
        book(&market, 1100, "0.5"),
        trade(1150, "0.4"),
        book(&market, 1151, "0.45"),
        trade(1152, "0.45"),
        trade(1153, "0.45"),
        trade(1154, "0.44"),
    ];
    let run = |events: &[Event], horizon| {
        replay(&market, &config(), events, &[1150], horizon, |_, _| {
            Some(Order::Maker {
                side: Side::Up,
                limit: d("0.45"),
                shares: d("2"),
                expires_ms: 1170,
            })
        })
        .unwrap()
    };
    let censored = run(&events[..5], 1153);
    assert!(
        censored
            .trials
            .iter()
            .all(|trial| trial.rows[0].fills.is_empty() && trial.rows[0].right_censored)
    );
    let report = run(&events, 1190);
    assert_eq!(report, run(&events, 1190));
    assert!(report.trials[0].rows[0].fills.is_empty());
    assert_eq!(report.trials[1].rows[0].fills[0].received_ms, 1154);
    assert!(!report.trials[1].rows[0].right_censored);
    let mut with_gap = events[..3].to_vec();
    with_gap.push(Event {
        received_ms: 1152,
        data: EventData::Gap(Side::Up),
    });
    with_gap.push(trade(1154, "0.44"));
    let gap_report = run(&with_gap, 1190);
    assert!(
        gap_report
            .trials
            .iter()
            .all(|trial| { trial.rows[0].fills.is_empty() && trial.rows[0].right_censored })
    );
}

#[test]
fn gaps_invalidate_depth_and_invalid_timelines_skip_callbacks() {
    let market = market(true);
    let events = [
        book(&market, 1100, "0.5"),
        Event {
            received_ms: 1140,
            data: EventData::Gap(Side::Up),
        },
    ];
    let report = replay(
        &market,
        &config(),
        &events,
        &[1150, 1160],
        1200,
        |time, _| {
            (time == 1150).then(|| Order::Taker {
                side: Side::Up,
                limit: d("0.6"),
                shares: d("1"),
            })
        },
    )
    .unwrap();
    assert_eq!(report.gaps, 1);
    let trial = &report.trials[0];
    assert_eq!(
        (trial.attempted, trial.skipped, trial.unavailable),
        (1, 1, 1)
    );
    let mut reversed = events;
    reversed.reverse();
    assert!(
        replay(&market, &config(), &reversed, &[1150], 1200, |_, _| panic!(
            "invalid input"
        ))
        .is_err()
    );
    let mut stale = config();
    stale.taker_delay_ms = 250;
    assert!(
        replay(&market, &stale, &[], &[1150], 1200, |_, _| panic!(
            "invalid delay"
        ))
        .is_err()
    );
}

#[test]
fn settles_ties_using_the_market_rule() {
    for inclusive in [true, false] {
        let market = market(inclusive);
        let events = [
            book(&market, 1100, "0.5"),
            Event {
                received_ms: 301010,
                data: EventData::Settlement {
                    rule_hash: market.spec().rule_hash.clone(),
                    value: d("100"),
                },
            },
        ];
        let report = replay(&market, &config(), &events, &[1150], 301010, |_, _| {
            Some(Order::Taker {
                side: Side::Up,
                limit: d("0.5"),
                shares: d("1"),
            })
        })
        .unwrap();
        assert_eq!(
            report.trials[0].rows[0].entitlement,
            Some(Decimal::from(u8::from(inclusive)))
        );
        assert_eq!(report.trials[0].unresolved, 0);
    }
}
