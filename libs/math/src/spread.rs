use rust_decimal::Decimal;

/// Mid-price: (bid + ask) / 2.
pub fn mid_price(bid: Decimal, ask: Decimal) -> Decimal {
    (bid + ask) / Decimal::from(2)
}

/// Absolute spread: ask - bid.
pub fn absolute_spread(bid: Decimal, ask: Decimal) -> Decimal {
    ask - bid
}

/// Relative spread: (ask - bid) / mid.
pub fn relative_spread(bid: Decimal, ask: Decimal) -> Option<Decimal> {
    let mid = mid_price(bid, ask);
    if mid.is_zero() {
        return None;
    }
    Some(absolute_spread(bid, ask) / mid)
}

/// Spread in basis points: relative_spread × 10_000.
pub fn basis_points_spread(bid: Decimal, ask: Decimal) -> Option<Decimal> {
    relative_spread(bid, ask).map(|r| r * Decimal::from(10_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn mid_price_known() {
        assert_eq!(mid_price(dec!(100), dec!(102)), dec!(101));
    }

    #[test]
    fn absolute_spread_known() {
        assert_eq!(absolute_spread(dec!(100), dec!(102)), dec!(2));
    }

    #[test]
    fn relative_spread_known() {
        // spread=2, mid=101 → 2/101
        let rs = relative_spread(dec!(100), dec!(102)).unwrap();
        let expected = dec!(2) / dec!(101);
        assert_eq!(rs, expected);
    }

    #[test]
    fn basis_points_spread_known() {
        // 2/101 * 10000 ≈ 198.0198...
        let bps = basis_points_spread(dec!(100), dec!(102)).unwrap();
        let expected = dec!(2) / dec!(101) * dec!(10000);
        assert_eq!(bps, expected);
    }
}
