//! Collateral checks for long Polymarket outcome tokens.
//!
//! All amounts are exact fixed-point USDC in millionths. The caller supplies
//! already validated venue amounts, including a conservative fee reserve for
//! each pending or unknown buy. This module has no market or settlement state.

/// The maximum cash at risk on a long outcome if it pays zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BinaryExposure {
    worst_case_loss_atoms: u128,
}

impl BinaryExposure {
    /// Combine acquisition cost and fees without rounding or wrapping.
    pub fn new(acquisition_cost_atoms: u128, fee_atoms: u128) -> Result<Self, BinaryRiskError> {
        let worst_case_loss_atoms = acquisition_cost_atoms
            .checked_add(fee_atoms)
            .ok_or(BinaryRiskError::AmountOverflow)?;
        Ok(Self {
            worst_case_loss_atoms,
        })
    }

    pub fn worst_case_loss_atoms(self) -> u128 {
        self.worst_case_loss_atoms
    }
}

/// A caller-supplied Polymarket cash budget for one collateral calculation.
///
/// Construction is a trust boundary. Pass only Polymarket cash allocated to
/// this calculation, including any amounts already reserved for the exposures
/// that the caller will supply. Supply each exposure exactly once.
///
/// ```compile_fail
/// use glitch_risk::binary::{assert_fully_collateralised, BinaryExposure};
///
/// struct HyperliquidEquity(u128);
/// let equity = HyperliquidEquity(100);
/// assert_fully_collateralised(BinaryExposure::new(10, 1).unwrap(), &equity);
/// ```
#[derive(Debug)]
pub struct PolymarketCollateral {
    available_atoms: u128,
}

impl PolymarketCollateral {
    pub fn from_atoms(available_atoms: u128) -> Self {
        Self { available_atoms }
    }

    pub fn available_atoms(&self) -> u128 {
        self.available_atoms
    }

    /// Charge the same budget for acquired, pending and unknown exposure.
    ///
    /// A failed reservation leaves the budget intact. The caller must carry
    /// unresolved exposure into its next calculation until verified resolution.
    pub fn reserve(&mut self, exposure: BinaryExposure) -> Result<(), BinaryRiskError> {
        assert_fully_collateralised(exposure, self)?;
        self.available_atoms -= exposure.worst_case_loss_atoms();
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryRiskError {
    AmountOverflow,
    InsufficientCollateral,
}

/// Check one exposure against the remaining budget without reserving it.
/// Use [PolymarketCollateral::reserve] when checking multiple legs.
pub fn assert_fully_collateralised(
    position: BinaryExposure,
    collateral: &PolymarketCollateral,
) -> Result<(), BinaryRiskError> {
    if position.worst_case_loss_atoms() > collateral.available_atoms() {
        return Err(BinaryRiskError::InsufficientCollateral);
    }
    Ok(())
}
