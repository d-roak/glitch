//! Test driver for the Python Decimal oracle. Reads tab-separated synthetic cases.
#![allow(clippy::unwrap_used, clippy::panic)]
use glitch_polymarket::{
    Book, Decimal, Level, Market, MarketSpec, QuoteTime, complete_set, estimate_buy, fee_for,
};
use std::io::{self, BufRead};

fn decimal(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn book(market: &Market, token: &str, levels: &str) -> Book {
    let asks = levels
        .split(',')
        .map(|pair| {
            let (price, size) = pair.split_once(':').unwrap();
            Level::new(decimal(price), decimal(size)).unwrap()
        })
        .collect();
    Book::new(
        market.spec().condition_id.clone(),
        token.into(),
        100,
        100,
        vec![],
        asks,
    )
    .unwrap()
}

fn actual(input: &[&str]) -> String {
    let [
        rate,
        exponent,
        fee_quantity,
        fee_price,
        shares,
        asks_up,
        asks_down,
        buffer,
    ] = input
    else {
        panic!("malformed parity case");
    };
    let market = Market::new(MarketSpec {
        asset: "BTC".into(),
        condition_id: format!("0x{}", "a".repeat(64)),
        up_token: "1".into(),
        down_token: "2".into(),
        start_ms: 0,
        end_ms: 300_000,
        strike: decimal("100"),
        oracle: "chainlink_twap60".into(),
        twap_seconds: 60,
        rule_hash: "b".repeat(64),
        tick_size: decimal("0.0001"),
        min_shares: decimal("0.01"),
        fee_rate: decimal(rate),
        fee_exponent: exponent.parse().unwrap(),
        up_inclusive: true,
    })
    .unwrap();
    let up = book(&market, "1", asks_up);
    let down = book(&market, "2", asks_down);
    let shares = decimal(shares);
    let time = QuoteTime {
        now_ms: 100,
        max_age_ms: 0,
    };
    let fee = fee_for(&market, decimal(fee_quantity), decimal(fee_price)).unwrap();
    let buy = estimate_buy(&market, &up, shares, time).unwrap();
    let plan = complete_set(&market, &up, &down, shares, decimal(buffer), time).unwrap();
    let floor = plan.map_or_else(|| "-".into(), |plan| plan.net_floor.to_string());
    format!(
        "{fee}|{}|{}|{}|{}|{floor}",
        buy.notional, buy.fee, buy.total_cost, buy.limit_price
    )
}

fn main() -> io::Result<()> {
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let line = line?;
        let (input, expected) = line.rsplit_once('\t').unwrap();
        let fields: Vec<_> = input.split('\t').collect();
        assert_eq!(actual(&fields), expected, "case {}: {input}", index + 1);
    }
    Ok(())
}
