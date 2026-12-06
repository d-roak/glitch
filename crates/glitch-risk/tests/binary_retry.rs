#![allow(clippy::unwrap_used)]

use glitch_risk::binary::{
    BinaryExposure, BinaryRiskError, PolymarketCollateral, VerifiedFinality,
};
use proptest::prelude::*;

fn reserve(
    cash: &mut PolymarketCollateral,
    leg_id: u64,
    shares: u128,
    cost: u128,
    fees: u128,
) -> Result<(), BinaryRiskError> {
    cash.reserve(leg_id, BinaryExposure::new(shares, cost, fees)?)
}

proptest! {
    #[test]
    fn retry_never_charges_the_same_open_leg_twice(
        leg_id in any::<u64>(),
        cost in 1u128..=10_000_000,
        fees in 0u128..=100_000,
        spare_cash in 0u128..=10_000_000,
        extra_shares in 0u128..=10_000_000,
    ) {
        let debit = cost + fees;
        let shares = cost + extra_shares;
        // Leave enough cash to fund a second submission so the duplicate leg
        // is the only reason for rejecting it.
        let mut cash = PolymarketCollateral::from_atoms(2 * debit + spare_cash);
        reserve(&mut cash, leg_id, shares, cost, fees).unwrap();
        prop_assert_eq!(cash.available_atoms(), debit + spare_cash);

        let retry = reserve(&mut cash, leg_id, shares, cost, fees);
        prop_assert_eq!(cash.available_atoms(), debit + spare_cash);
        prop_assert!(retry.is_err());
    }

    #[test]
    fn repeated_unfilled_finality_does_not_inflate_cash(
        leg_id in any::<u64>(),
        cost in 1u128..=10_000_000,
        fees in 0u128..=100_000,
        spare_cash in 0u128..=10_000_000,
    ) {
        let initial_cash = cost + fees + spare_cash;
        let mut cash = PolymarketCollateral::from_atoms(initial_cash);
        reserve(&mut cash, leg_id, cost, cost, fees).unwrap();

        prop_assert_eq!(cash.reserve(leg_id, BinaryExposure::new(cost, cost, fees).unwrap()), Err(BinaryRiskError::DuplicateLeg));
        prop_assert_eq!(cash.available_atoms(), spare_cash);
        cash.finalize(leg_id, VerifiedFinality::Unfilled).unwrap();
        prop_assert_eq!(cash.available_atoms(), initial_cash);
        prop_assert_eq!(
            cash.finalize(leg_id, VerifiedFinality::Unfilled),
            Err(BinaryRiskError::UnknownOrFinalizedLeg)
        );
        prop_assert_eq!(cash.available_atoms(), initial_cash);
    }
}
