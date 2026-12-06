#![allow(clippy::unwrap_used)]

use glitch_exec_pm::{Direction, Limits, Order, prepare_order};
use glitch_polymarket::{Book, Decimal, Level, Market, MarketSpec, Side};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

const NOW: u64 = 10_000;

fn decimal(value: &str) -> Decimal {
    value.parse().unwrap()
}

fn scaled_decimal(units: u64, places: usize) -> Decimal {
    let scale = 10_u64.pow(places as u32);
    decimal(&format!("{}.{:0places$}", units / scale, units % scale))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        rng_seed: RngSeed::Fixed(273),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn paper_fee_reserve_rounds_peak_then_adds_one_cash_quantum_per_share(
        share_hundredths in 100_u64..=10_000,
        rate_ten_thousandths in 700_u64..=1_000,
        fee_exponent in 1_u8..=4,
    ) {
        let shares = scaled_decimal(share_hundredths, 2);
        let price = decimal("0.5");
        let market = Market::new(MarketSpec {
            asset: "BTC".into(),
            condition_id: format!("0x{}", "a".repeat(64)),
            up_token: "123".into(),
            down_token: "456".into(),
            start_ms: 0,
            end_ms: 300_000,
            strike: decimal("100000"),
            oracle: "chainlink_twap60".into(),
            twap_seconds: 60,
            rule_hash: "b".repeat(64),
            tick_size: decimal("0.001"),
            min_shares: decimal("1"),
            fee_rate: decimal("0.07"),
            fee_exponent,
            up_inclusive: true,
        }).unwrap();
        let book = Book::new(
            market.spec().condition_id.clone(),
            market.token_for(Side::Up).into(),
            NOW,
            NOW,
            vec![Level::new(decimal("0.49"), shares).unwrap()],
            vec![Level::new(price, shares).unwrap()],
        ).unwrap();
        let prepared = prepare_order(
            &market,
            &book,
            Order {
                client_id: "paper_fee_property",
                outcome: Side::Up,
                direction: Direction::Buy,
                shares,
                limit_price: price,
            },
            Limits {
                // Keep the historical oversized reserve below the cap so it reaches the assertion.
                max_order_cash: decimal("2000"),
                max_total_position_shares: shares,
                max_fee_rate: scaled_decimal(rate_ten_thousandths, 4),
                max_age_ms: 2_000,
                minimum_remaining_ms: 30_000,
            },
            NOW,
        ).unwrap();

        // The peak factor is 1/4^exponent. The input scales contribute
        // 10^-6, so divide by another 10 to count 10^-5 cash quanta.
        let peak_quanta = (share_hundredths * rate_ten_thousandths)
            .div_ceil(10 * 4_u64.pow(fee_exponent.into()));
        // Measure the total in 10^-7 USDC so hundredths of a share are exact.
        let expected = scaled_decimal(peak_quanta * 100 + share_hundredths, 7);
        prop_assert_eq!(prepared.fee_reserve(), expected);
    }
}
