use std::{collections::BTreeMap, collections::btree_map::Entry};

/// ```compile_fail,E0609
/// use glitch_risk::binary::BinaryExposure;
/// let mut position = BinaryExposure::new(1_000_000, 500_000, 1_000).unwrap();
/// position.leverage = 2;
/// ```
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerifiedFinality {
    Unfilled,
    ZeroPayout,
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

pub fn assert_fully_collateralised(
    position: BinaryExposure,
    collateral: &PolymarketCollateral,
) -> Result<(), BinaryRiskError> {
    if position.worst_case_loss_atoms() > collateral.available_atoms() {
        return Err(BinaryRiskError::InsufficientCollateral);
    }
    Ok(())
}
