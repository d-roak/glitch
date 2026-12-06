use glitch_risk::binary::{
    BinaryExposure, BinaryRiskError, PolymarketCollateral, assert_fully_collateralised,
};

#[test]
fn zero_payout_loses_exact_acquisition_cost_and_fees() -> Result<(), BinaryRiskError> {
    let exposure = BinaryExposure::new(1_234_567, 1_234_567, 23)?;
    assert_eq!(exposure.worst_case_loss_atoms(), 1_234_590);
    assert_eq!(
        assert_fully_collateralised(exposure, &PolymarketCollateral::from_atoms(1_234_589)),
        Err(BinaryRiskError::InsufficientCollateral),
    );
    assert_eq!(
        assert_fully_collateralised(exposure, &PolymarketCollateral::from_atoms(1_234_590)),
        Ok(()),
    );
    Ok(())
}

#[test]
fn pending_unknown_and_acquired_exposure_share_the_same_budget() -> Result<(), BinaryRiskError> {
    let mut budget = PolymarketCollateral::from_atoms(100);
    let acquired = BinaryExposure::new(18, 18, 2)?;
    let pending = BinaryExposure::new(36, 36, 4)?;
    let unknown = BinaryExposure::new(37, 37, 3)?;
    for (id, exposure) in [(1, acquired), (2, pending), (3, unknown)] {
        budget.reserve(id, exposure)?;
    }
    assert_eq!(budget.available_atoms(), 0);
    assert_eq!(
        budget.reserve(4, BinaryExposure::new(1, 1, 0)?),
        Err(BinaryRiskError::InsufficientCollateral),
    );
    assert_eq!(budget.available_atoms(), 0);
    Ok(())
}

#[test]
fn rejected_reservation_leaves_cash_available() -> Result<(), BinaryRiskError> {
    let mut budget = PolymarketCollateral::from_atoms(50);
    assert_eq!(
        budget.reserve(4, BinaryExposure::new(50, 50, 1)?),
        Err(BinaryRiskError::InsufficientCollateral),
    );
    assert_eq!(budget.available_atoms(), 50);
    budget.reserve(4, BinaryExposure::new(49, 49, 1)?)?;
    assert_eq!(budget.available_atoms(), 0);
    Ok(())
}

#[test]
fn cost_and_fee_overflow_is_rejected() -> Result<(), BinaryRiskError> {
    assert_eq!(
        BinaryExposure::new(u128::MAX, u128::MAX, 1),
        Err(BinaryRiskError::AmountOverflow),
    );
    let exposure = BinaryExposure::new(u128::MAX - 1, u128::MAX - 1, 1)?;
    assert_eq!(exposure.worst_case_loss_atoms(), u128::MAX);
    Ok(())
}
