//! Offline cash accounting for long Polymarket outcome tokens.
//!
//! Cash amounts are exact millionths of USDC. Quantities are millionths of a
//! share. One USDC per share makes the maximum payout numerically equal to the
//! share quantity in these units. Callers supply validated purchase amounts,
//! conservative fees, and independently verified finality.

use std::{collections::BTreeMap, collections::btree_map::Entry};

/// The loss on a long outcome if it pays zero is the acquisition cost plus fees.
/// This follows from the zero-or-one payoff in <https://arxiv.org/html/2605.10400v2>,
/// with acquisition fees included as an additional cash outflow.
///
/// ```compile_fail,E0609
/// use glitch_risk::binary::BinaryExposure;
/// let mut position = BinaryExposure::new(1_000_000, 500_000, 1_000).unwrap();
/// position.leverage = 2;
/// ```
///
/// ```compile_fail,E0609
/// use glitch_risk::binary::BinaryExposure;
/// let mut position = BinaryExposure::new(1_000_000, 500_000, 1_000).unwrap();
/// position.margin = 250_000;
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BinaryExposure {
    worst_case_loss_atoms: u128,
    max_payout_atoms: u128,
}

impl BinaryExposure {
    pub fn new(
        share_atoms: u128,
        acquisition_cost_atoms: u128,
        fee_atoms: u128,
    ) -> Result<Self, BinaryRiskError> {
        if share_atoms == 0 || acquisition_cost_atoms > share_atoms {
            return Err(BinaryRiskError::InvalidAcquisition);
        }
        let worst_case_loss_atoms = acquisition_cost_atoms
            .checked_add(fee_atoms)
            .ok_or(BinaryRiskError::AmountOverflow)?;
        Ok(Self {
            worst_case_loss_atoms,
            max_payout_atoms: share_atoms,
        })
    }

    pub fn worst_case_loss_atoms(self) -> u128 {
        self.worst_case_loss_atoms
    }
}

/// A Polymarket-only, in-memory cash ledger. The caller attests that the
/// starting amount is uncommitted Polymarket cash and supplies stable,
/// ledger-unique IDs for legs.
///
/// ```compile_fail,E0308
/// use glitch_risk::{account::AccountSnapshot, binary::{assert_fully_collateralised, BinaryExposure}};
/// fn wrong_venue(exposure: BinaryExposure, native_perpetuals: &AccountSnapshot) {
///     let _result = assert_fully_collateralised(exposure, native_perpetuals);
/// }
/// ```
#[derive(Debug)]
pub struct PolymarketCollateral {
    available_atoms: u128,
    legs: BTreeMap<u64, Option<BinaryExposure>>,
}

/// Final evidence for the entire reserved leg. The caller must verify the
/// specific leg and its outcome before constructing this value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerifiedFinality {
    /// Confirmed terminal order with no fills and no charges.
    Unfilled,
    /// Confirmed final resolution with zero payout.
    ZeroPayout,
    /// Actual collateral received after redemption, bounded by the reserved shares.
    Redeemed { proceeds_atoms: u128 },
}

impl PolymarketCollateral {
    pub fn from_atoms(available_atoms: u128) -> Self {
        Self {
            available_atoms,
            legs: BTreeMap::new(),
        }
    }

    pub fn available_atoms(&self) -> u128 {
        self.available_atoms
    }

    /// Charge the full worst-case cost for acquired, pending and unknown legs.
    pub fn reserve(
        &mut self,
        leg_id: u64,
        exposure: BinaryExposure,
    ) -> Result<(), BinaryRiskError> {
        let Entry::Vacant(leg) = self.legs.entry(leg_id) else {
            return Err(BinaryRiskError::DuplicateLeg);
        };
        self.available_atoms = self
            .available_atoms
            .checked_sub(exposure.worst_case_loss_atoms())
            .ok_or(BinaryRiskError::InsufficientCollateral)?;
        leg.insert(Some(exposure));
        Ok(())
    }

    /// Finalize once. A filled leg's acquisition cost remains spent. Only
    /// confirmed redemption proceeds or a confirmed no-cost cancellation
    /// increase available cash. Match and timeout are insufficient evidence.
    pub fn finalize(
        &mut self,
        leg_id: u64,
        finality: VerifiedFinality,
    ) -> Result<(), BinaryRiskError> {
        let reservation = self
            .legs
            .get_mut(&leg_id)
            .ok_or(BinaryRiskError::UnknownOrFinalizedLeg)?;
        let exposure = reservation.ok_or(BinaryRiskError::UnknownOrFinalizedLeg)?;
        let credit = match finality {
            VerifiedFinality::Unfilled => exposure.worst_case_loss_atoms(),
            VerifiedFinality::ZeroPayout => 0,
            VerifiedFinality::Redeemed { proceeds_atoms } => {
                if proceeds_atoms == 0 || proceeds_atoms > exposure.max_payout_atoms {
                    return Err(BinaryRiskError::InvalidPayout);
                }
                proceeds_atoms
            }
        };
        self.available_atoms = self
            .available_atoms
            .checked_add(credit)
            .ok_or(BinaryRiskError::AmountOverflow)?;
        *reservation = None;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryRiskError {
    AmountOverflow,
    InsufficientCollateral,
    InvalidAcquisition,
    InvalidPayout,
    DuplicateLeg,
    UnknownOrFinalizedLeg,
}

/// Check one exposure against the remaining budget without reserving it.
/// Use [PolymarketCollateral::reserve] when admitting a leg.
pub fn assert_fully_collateralised(
    position: BinaryExposure,
    collateral: &PolymarketCollateral,
) -> Result<(), BinaryRiskError> {
    if position.worst_case_loss_atoms() > collateral.available_atoms() {
        return Err(BinaryRiskError::InsufficientCollateral);
    }
    Ok(())
}
