use glitch_risk::binary::{
    BinaryExposure, BinaryRiskError, PolymarketCollateral, VerifiedFinality,
};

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
