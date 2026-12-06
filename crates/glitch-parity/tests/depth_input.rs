use glitch_polymarket::{Book, Decimal, Error, Level};
use proptest::prelude::*;

fn decimal(value: &str) -> Decimal {
    value.parse().unwrap()
}

proptest! {
    #[test]
    fn public_depth_rejects_prices_and_sizes_outside_their_domains(
        buy in any::<bool>(),
        outside_ticks in 0i32..=1_000,
        size_atoms in 0i32..=1_000,
    ) {
        let bid = decimal("0.4");
        let ask = decimal("0.6");
        let displayed = decimal("10");
        let book = Book::new(
            format!("0x{}", "a".repeat(64)),
            "1".into(),
            1,
            1,
            vec![Level::new(bid, displayed).unwrap()],
            vec![Level::new(ask, displayed).unwrap()],
        ).unwrap();
        let executable = if buy { ask } else { bid };
        let one = decimal("1");
        prop_assert!(book.check_limit_depth(buy, executable, one).is_ok());

        let invalid_price_ticks = if buy { 100 + outside_ticks } else { -outside_ticks };
        let invalid_limit = decimal(&format!("{invalid_price_ticks}e-2"));
        let invalid_size = decimal(&format!("{}e-2", -size_atoms));
        prop_assert!(matches!(book.check_limit_depth(buy, invalid_limit, one), Err(Error::Decimal)));
        prop_assert!(matches!(book.check_limit_depth(buy, executable, invalid_size), Err(Error::Decimal)));
    }
}
