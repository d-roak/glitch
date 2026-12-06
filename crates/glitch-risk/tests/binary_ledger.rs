use glitch_risk::binary::{
    BinaryExposure, BinaryRiskError, PolymarketCollateral, VerifiedFinality,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn unresolved_retries_and_cancellation_account_for_one_reservation(
        cost_atoms in 1_u128..=10_000_000,
        fee_atoms in 0_u128..=1_000_000,
        extra_share_atoms in 0_u128..=10_000_000,
        cash_buffer_atoms in 0_u128..=10_000_000,
        leg_id in any::<u64>(),
        retries in 1_usize..=8,
    ) {
        let share_atoms = cost_atoms + extra_share_atoms;
        let reserved_atoms = cost_atoms + fee_atoms;
        // Fund a second debit so insufficient cash cannot mask a duplicate charge.
        let remaining_atoms = reserved_atoms + cash_buffer_atoms;
        let initial_atoms = reserved_atoms + remaining_atoms;
        let mut cash = PolymarketCollateral::from_atoms(initial_atoms);
        let leg = BinaryExposure::new(share_atoms, cost_atoms, fee_atoms)
            .map_err(|error| TestCaseError::fail(format!("generated acquisition rejected: {error:?}")))?;

        prop_assert_eq!(cash.reserve(leg_id, leg), Ok(()));
        prop_assert_eq!(cash.available_atoms(), remaining_atoms);
        for _ in 0..retries {
            let retry = cash.reserve(leg_id, leg);
            prop_assert_eq!(cash.available_atoms(), remaining_atoms);
            prop_assert_eq!(retry, Err(BinaryRiskError::DuplicateLeg));
        }

        prop_assert_eq!(cash.finalize(leg_id, VerifiedFinality::Unfilled), Ok(()));
        prop_assert_eq!(cash.available_atoms(), initial_atoms);
        for _ in 0..retries {
            prop_assert_eq!(
                cash.finalize(leg_id, VerifiedFinality::Unfilled),
                Err(BinaryRiskError::UnknownOrFinalizedLeg)
            );
            prop_assert_eq!(cash.available_atoms(), initial_atoms);
        }
        prop_assert_eq!(cash.reserve(leg_id, leg), Err(BinaryRiskError::DuplicateLeg));
        prop_assert_eq!(cash.available_atoms(), initial_atoms);
    }
}

#[test]
fn unsettled_legs_cannot_reuse_cash() -> Result<(), BinaryRiskError> {
    let mut cash = PolymarketCollateral::from_atoms(1_000_000);
    let pending = BinaryExposure::new(1_000_000, 550_000, 50_000)?;
    let unknown = BinaryExposure::new(1_000_000, 390_000, 10_000)?;
    cash.reserve(1, pending)?;
    assert_eq!(cash.available_atoms(), 400_000);
    assert_eq!(cash.reserve(1, pending), Err(BinaryRiskError::DuplicateLeg));
    cash.reserve(2, unknown)?;
    assert_eq!(
        cash.reserve(3, unknown),
        Err(BinaryRiskError::InsufficientCollateral)
    );
    assert_eq!(cash.available_atoms(), 0);

    cash.finalize(1, VerifiedFinality::ZeroPayout)?;
    assert_eq!(cash.available_atoms(), 0);
    cash.finalize(
        2,
        VerifiedFinality::Redeemed {
            proceeds_atoms: 1_000_000,
        },
    )?;
    assert_eq!(cash.available_atoms(), 1_000_000);
    assert_eq!(
        cash.finalize(2, VerifiedFinality::Unfilled),
        Err(BinaryRiskError::UnknownOrFinalizedLeg)
    );
    assert_eq!(cash.reserve(2, unknown), Err(BinaryRiskError::DuplicateLeg));
    assert_eq!(cash.available_atoms(), 1_000_000);
    Ok(())
}

#[test]
fn invalid_credit_leaves_reservation_intact() -> Result<(), BinaryRiskError> {
    let mut cash = PolymarketCollateral::from_atoms(u128::MAX);
    let leg = BinaryExposure::new(100, 25, 1)?;
    cash.reserve(1, leg)?;
    assert_eq!(
        cash.finalize(
            1,
            VerifiedFinality::Redeemed {
                proceeds_atoms: 101
            }
        ),
        Err(BinaryRiskError::InvalidPayout)
    );
    assert_eq!(
        cash.finalize(
            1,
            VerifiedFinality::Redeemed {
                proceeds_atoms: 100
            }
        ),
        Err(BinaryRiskError::AmountOverflow)
    );
    assert_eq!(cash.available_atoms(), u128::MAX - 26);
    cash.finalize(1, VerifiedFinality::Unfilled)?;
    assert_eq!(cash.available_atoms(), u128::MAX);
    Ok(())
}

#[test]
fn acquisition_cost_cannot_exceed_one_per_share() {
    assert_eq!(
        BinaryExposure::new(0, 0, 0),
        Err(BinaryRiskError::InvalidAcquisition)
    );
    assert_eq!(
        BinaryExposure::new(400_000, 400_001, 0),
        Err(BinaryRiskError::InvalidAcquisition)
    );
}
