//! Offline sender-account allocation and reconciliation for one chain.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};

use thiserror::Error;

use crate::{ChainCatalog, ChainProfile, ProfileError, Reserve};

pub type Address = [u8; 20];
pub type Hash = [u8; 32];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Block {
    pub number: u64,
    pub hash: Hash,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Taker,
    MakerUpdate,
    Maintenance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LaneKind {
    pub role: Role,
    pub delegated: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct AccountSnapshot {
    pub block: Block,
    pub kind: LaneKind,
    pub address: Address,
    pub nonce: u64,
    pub balance: u128,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpendLimits {
    pub gas_limit: u64,
    pub max_fee: u128,
    /// Use zero when the bid is funded outside the sender account.
    pub eoa_bid: u128,
}

impl SpendLimits {
    fn floor(self, profile: &ChainProfile) -> Result<u128, Reject> {
        if self.gas_limit == 0
            || self.gas_limit > profile.rules().limits.tx_gas
            || self.max_fee == 0
        {
            return Err(Reject::InvalidLimits);
        }
        let reserve = match profile.rules().reserve {
            Reserve::None {} => 0,
            Reserve::MinBalance { wei, .. } => wei.0,
        };
        u128::from(self.gas_limit)
            .checked_mul(self.max_fee)
            .and_then(|gas| gas.checked_add(reserve))
            .and_then(|subtotal| subtotal.checked_add(self.eoa_bid))
            .ok_or(Reject::InvalidLimits)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Ready,
    InFlight,
    Unknown,
    Quarantined,
}

/// An in-memory reservation. A future journal must persist its identity before signing.
#[derive(Debug)]
pub struct Assignment {
    chain_id: u64,
    address: Address,
    nonce: u64,
    intent: Hash,
    target: u64,
    reservation: Arc<()>,
    limits: SpendLimits,
}

impl Assignment {
    pub fn chain_id(&self) -> u64 {
        self.chain_id
    }
    pub fn address(&self) -> Address {
        self.address
    }
    pub fn nonce(&self) -> u64 {
        self.nonce
    }
    pub fn intent(&self) -> Hash {
        self.intent
    }
    pub fn target(&self) -> u64 {
        self.target
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Observation {
    /// An identified transaction for this intent completed, even if it reverted.
    Landed,
    /// A transaction outside this intent consumed the assigned nonce.
    Foreign,
    Seen,
    /// All versions of this attempt were checked and none is visible.
    Absent,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Reject {
    #[error("invalid or duplicate account snapshot")]
    InvalidSnapshot,
    #[error("stale or foreign lane assignment")]
    StaleAssignment,
    #[error("stale or inconsistent chain evidence")]
    InvalidEvidence,
    #[error("invalid or overflowing spend limits")]
    InvalidLimits,
    #[error("replacement changes the lane assignment or intent")]
    DifferentIntent,
    #[error("replacement lowers the priority fee")]
    TipLowered,
    #[error("replacement fee cap does not meet the minimum bump")]
    FeeBumpTooSmall,
    #[error("invalid fee or fee exceeds the reservation")]
    InvalidFee,
    #[error("no replacement policy is configured for this block")]
    MissingReplacementPolicy,
}

#[derive(Debug, Error)]
pub enum AcquireError {
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error(transparent)]
    Lane(#[from] Reject),
}

struct Lane {
    snapshot: AccountSnapshot,
    state: State,
    reservation: Option<Arc<()>>,
}

pub struct LaneBook {
    chain_id: u64,
    lanes: BTreeMap<Address, Lane>,
}

impl LaneBook {
    /// All reads must come from the same authoritative block hash.
    pub fn from_snapshot(
        chain_id: u64,
        block: Block,
        accounts: impl IntoIterator<Item = AccountSnapshot>,
    ) -> Result<Self, Reject> {
        if chain_id == 0 || block.hash == [0; 32] {
            return Err(Reject::InvalidSnapshot);
        }
        let mut lanes = BTreeMap::new();
        for snapshot in accounts {
            if snapshot.block != block || snapshot.address == [0; 20] {
                return Err(Reject::InvalidSnapshot);
            }
            let Entry::Vacant(entry) = lanes.entry(snapshot.address) else {
                return Err(Reject::InvalidSnapshot);
            };
            entry.insert(Lane {
                snapshot,
                state: State::Ready,
                reservation: None,
            });
        }
        Ok(Self { chain_id, lanes })
    }

    pub fn acquire(
        &mut self,
        catalog: &ChainCatalog,
        kind: LaneKind,
        target: u64,
        limits: SpendLimits,
        intent: Hash,
    ) -> Result<Option<Assignment>, AcquireError> {
        let floor = limits.floor(catalog.at(self.chain_id, target)?)?;
        let Some(lane) = self.lanes.values_mut().find(|lane| {
            let snapshot = lane.snapshot;
            lane.state == State::Ready
                && snapshot.kind == kind
                && snapshot.balance >= floor
                && snapshot.block.number < target
                && snapshot.nonce < u64::MAX
        }) else {
            return Ok(None);
        };
        let reservation = Arc::new(());
        lane.reservation = Some(Arc::clone(&reservation));
        lane.state = State::InFlight;
        Ok(Some(Assignment {
            chain_id: self.chain_id,
            address: lane.snapshot.address,
            nonce: lane.snapshot.nonce,
            intent,
            target,
            reservation,
            limits,
        }))
    }

    pub fn mark_unknown(&mut self, assignment: &Assignment) -> Result<(), Reject> {
        self.active(assignment)?.state = State::Unknown;
        Ok(())
    }

    /// The caller validates chain lineage, finality and transaction identity.
    /// Evidence from a speculative or detached fork must never enter this method.
    pub fn reconcile(
        &mut self,
        assignment: &Assignment,
        block: Block,
        nonce_after: u64,
        balance_after: u128,
        observation: Observation,
    ) -> Result<State, Reject> {
        let lane = self.active(assignment)?;
        let snapshot = &mut lane.snapshot;
        if block.hash == [0; 32]
            || block.number <= snapshot.block.number
            || nonce_after < snapshot.nonce
        {
            return Err(Reject::InvalidEvidence);
        }
        let state = match observation {
            Observation::Landed if snapshot.nonce.checked_add(1) == Some(nonce_after) => {
                State::Ready
            }
            Observation::Foreign if nonce_after > snapshot.nonce => State::Quarantined,
            Observation::Absent if nonce_after == snapshot.nonce => {
                if block.number <= assignment.target {
                    snapshot.block = block;
                    return Ok(lane.state);
                }
                State::Ready
            }
            Observation::Seen if nonce_after == snapshot.nonce => {
                snapshot.block = block;
                return Ok(lane.state);
            }
            _ => return Err(Reject::InvalidEvidence),
        };
        snapshot.block = block;
        snapshot.nonce = nonce_after;
        snapshot.balance = balance_after;
        lane.state = state;
        lane.reservation = None;
        Ok(state)
    }

    fn active(&mut self, assignment: &Assignment) -> Result<&mut Lane, Reject> {
        if assignment.chain_id != self.chain_id {
            return Err(Reject::StaleAssignment);
        }
        self.lanes
            .get_mut(&assignment.address)
            .filter(|lane| {
                matches!(lane.state, State::InFlight | State::Unknown)
                    && lane
                        .reservation
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &assignment.reservation))
                    && lane.snapshot.nonce == assignment.nonce
            })
            .ok_or(Reject::StaleAssignment)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Fees {
    pub max_fee: u128,
    pub tip: u128,
}

/// Check fees for an unchanged reservation. This policy does not issue send permits.
pub fn can_replace(
    profile: &ChainProfile,
    original: &Assignment,
    old: Fees,
    replacement: &Assignment,
    new: Fees,
) -> Result<(), Reject> {
    if !Arc::ptr_eq(&original.reservation, &replacement.reservation) {
        return Err(Reject::DifferentIntent);
    }
    let rules = profile.rules();
    if profile.chain_id() != original.chain_id
        || !(rules.valid_from_block..=rules.valid_through_block).contains(&original.target)
    {
        return Err(Reject::MissingReplacementPolicy);
    }
    let policy = rules
        .replacement
        .as_ref()
        .ok_or(Reject::MissingReplacementPolicy)?;
    if [old, new].iter().any(|fee| {
        fee.max_fee == 0 || fee.tip > fee.max_fee || fee.max_fee > original.limits.max_fee
    }) {
        return Err(Reject::InvalidFee);
    }
    if new.tip < old.tip {
        return Err(Reject::TipLowered);
    }
    const BPS: u128 = 10_000;
    let bump = u128::from(policy.min_bump_bps);
    // Split before multiplying to keep the arithmetic exact near u128::MAX.
    let increase = (old.max_fee / BPS) * bump + ((old.max_fee % BPS) * bump).div_ceil(BPS);
    if old
        .max_fee
        .checked_add(increase)
        .is_none_or(|minimum| new.max_fee < minimum)
    {
        return Err(Reject::FeeBumpTooSmall);
    }
    Ok(())
}
