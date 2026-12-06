#![allow(clippy::unwrap_used)]

use glitch_polymarket::{Book, Decimal, Error, Level};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

fn hundredths(units: i32) -> Decimal {
    format!("{units}e-2").parse().unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        rng_seed: RngSeed::Fixed(299),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn public_depth_rejects_malformed_queries(
        bid_cents in 1..99,
        spread_cents in 1_i32..99,
        bid_size in 1..=10_000,
        ask_size in 1..=10_000,
        price_offset in 1_i32..=10_000,
        share_offset in 1_i32..=10_000,
    ) {
        let bid = hundredths(bid_cents);
        let ask = hundredths(bid_cents + spread_cents.min(99 - bid_cents));
        let book = Book::new(
            format!("0x{}", "a".repeat(64)),
            "123".into(),
            1_000,
            1_000,
            vec![Level::new(bid, hundredths(bid_size)).unwrap()],
            vec![Level::new(ask, hundredths(ask_size)).unwrap()],
        ).unwrap();

        for (buy, price, size) in [(true, ask, ask_size), (false, bid, bid_size)] {
            let shares = hundredths(size);
            prop_assert_eq!(book.check_limit_depth(buy, price, shares), Ok(()));
            prop_assert_eq!(
                book.check_limit_depth(buy, price, hundredths(size + 1)),
                Err(Error::Depth),
            );

            // Change one field at a time so either validation guard can regress independently.
            let invalid_limits = [
                hundredths(-price_offset),
                hundredths(0),
                hundredths(100),
                hundredths(100 + price_offset),
            ];
            let invalid_shares = [hundredths(-share_offset), hundredths(0)];
            let limit_results = invalid_limits.map(|limit| book.check_limit_depth(buy, limit, shares));
            let share_results = invalid_shares.map(|quantity| book.check_limit_depth(buy, price, quantity));
            prop_assert_eq!(
                (limit_results, share_results),
                ([Err(Error::Decimal); 4], [Err(Error::Decimal); 2]),
                "buy={}", buy,
            );
        }
    }
}
