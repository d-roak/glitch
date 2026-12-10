//! Typed offline bid evaluation and shadow evidence.

use std::{collections::BTreeMap, marker::PhantomData};

use glitch_chain::{ChainProfile, Ordering, ProfileHash};
use num_bigint::BigUint;

use crate::{GasBilling, tx_cost};

const SCALE: u128 = 1_000_000;
pub const EV_DENOMINATOR: u128 = SCALE * SCALE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BidError {
    #[error("Invalid probability, bid cap, or prior strength")]
    InvalidConfig,
    #[error("The block, mechanism, or gas inputs disagree with the profile")]
    InvalidCandidate,
    #[error("Auction requires pay-on-success, a minimum output and coherent timing probabilities")]
    UnsafeAuction,
    #[error("Bid arithmetic exceeds the supported width")]
    Overflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probability(u32);

impl Probability {
    pub(crate) const ZERO: Self = Self(0);

    pub fn new(ppm: u32) -> Result<Self, BidError> {
        (u128::from(ppm) <= SCALE)
            .then_some(Self(ppm))
            .ok_or(BidError::InvalidConfig)
    }

    pub fn ppm(self) -> u32 {
        self.0
    }

    fn scaled(self) -> u128 {
        u128::from(self.0)
    }
}

/// All three limits are required, in parts per million or wei as appropriate.
///
/// ```compile_fail
/// use glitch_mev::bid::BidConfig;
/// let config = BidConfig::new(0, 0); // Missing the bid cap.
/// ```
///
/// ```compile_fail
/// use glitch_mev::bid::{BidConfig, Probability};
/// let config = BidConfig::new(Probability::new(10_000)?, 0); // Missing minimum EV.
/// # Ok::<(), glitch_mev::bid::BidError>(())
/// ```
///
/// ```compile_fail
/// use glitch_mev::bid::{BidConfig, Probability};
/// let config = BidConfig::new(Probability::new(10_000)?, 0); // Missing minimum profit.
/// # Ok::<(), glitch_mev::bid::BidError>(())
/// ```
pub struct BidConfig {
    max_bid_fraction: Probability,
    min_ev: u128,
    min_profit: u128,
}

impl BidConfig {
    pub fn new(
        max_bid_fraction: Probability,
        min_ev: u128,
        min_profit: u128,
    ) -> Result<Self, BidError> {
        if max_bid_fraction.0 == 0 {
            return Err(BidError::InvalidConfig);
        }
        Ok(Self {
            max_bid_fraction,
            min_ev,
            min_profit,
        })
    }
}

/// Explicit conservative win prior and its sample weight per distinct observed bid.
pub struct FitConfig {
    prior: Probability,
    prior_weight: u32,
}

impl FitConfig {
    pub fn new(prior: Probability, prior_weight: u32) -> Result<Self, BidError> {
        if prior_weight == 0 {
            return Err(BidError::InvalidConfig);
        }
        Ok(Self {
            prior,
            prior_weight,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlockKey {
    pub chain: u64,
    pub actor: [u8; 32],
    pub block: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Sorted { position: u64 },
    Late { position: u64 },
    Other { position: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// Actual bid under this mechanism, in the same units as its grid.
    pub our_bid: u128,
    pub won: bool,
    pub placement: Option<Placement>,
    pub billed_gas: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowRow<M: Mechanism> {
    key: BlockKey,
    pub profile_hash: ProfileHash,
    pub decision: Result<Option<Bid<M>>, BidError>,
    pub winning_bid: Option<u128>,
    /// Leave absent when the shadow decision has no independently observed outcome.
    pub outcome: Option<Outcome>,
}

/// Append opportunities by chain, actor and block, partitioned by mechanism.
///
/// ```compile_fail
/// use glitch_mev::bid::{ObservationSet, OnchainAuction, PriorityFee};
/// let priority = ObservationSet::<PriorityFee>::default();
/// let mut auction = ObservationSet::<OnchainAuction>::default();
/// auction.merge(priority);
/// ```
pub struct ObservationSet<M: Mechanism>(BTreeMap<BlockKey, Vec<ShadowRow<M>>>);

impl<M: Mechanism> Default for ObservationSet<M> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<M: Mechanism> ObservationSet<M> {
    pub fn record(&mut self, row: ShadowRow<M>) {
        self.0.entry(row.key).or_default().push(row);
    }

    pub fn rows(&self, key: BlockKey) -> &[ShadowRow<M>] {
        self.0.get(&key).map_or(&[], Vec::as_slice)
    }

    pub fn merge(&mut self, other: Self) {
        for (key, mut rows) in other.0 {
            self.0.entry(key).or_default().append(&mut rows);
        }
    }

    pub fn fit(
        &self,
        key: BlockKey,
        profile_hash: &ProfileHash,
        config: &FitConfig,
    ) -> WinCurve<M> {
        let start = BlockKey { block: 0, ..key };
        let mut counts = BTreeMap::<u128, (u128, u128)>::new();
        for row in self.0.range(start..key).flat_map(|(_, rows)| rows) {
            if &row.profile_hash != profile_hash {
                continue;
            }
            if let Some(outcome) = row.outcome.filter(M::fit_outcome) {
                let (wins, samples) = counts.entry(outcome.our_bid).or_default();
                *wins += u128::from(outcome.won);
                *samples += 1;
            }
        }

        let prior_weight = u128::from(config.prior_weight);
        let mut pools: Vec<Pool> = Vec::new();
        for (bid, (wins, samples)) in counts {
            let mut pool = Pool {
                first_bid: bid,
                numerator: wins * SCALE + config.prior.scaled() * prior_weight,
                weight: samples + prior_weight,
            };
            while let Some(previous) = pools.last().filter(|previous| previous.above(&pool)) {
                pool = Pool {
                    first_bid: previous.first_bid,
                    numerator: previous.numerator + pool.numerator,
                    weight: previous.weight + pool.weight,
                };
                pools.truncate(pools.len() - 1);
            }
            pools.push(pool);
        }
        let steps: BTreeMap<_, _> = pools
            .into_iter()
            .map(|pool| (pool.first_bid, pool.probability()))
            .collect();
        let below = steps.first_key_value().map_or(config.prior, |(_, first)| {
            Probability(first.0.min(config.prior.0))
        });
        WinCurve {
            key,
            profile_hash: profile_hash.clone(),
            steps,
            below,
            mechanism: PhantomData,
        }
    }

    pub fn evaluate(
        &self,
        request: &Request<'_, M>,
        fit: &FitConfig,
        config: &BidConfig,
        grid: &[u128],
    ) -> ShadowRow<M> {
        let profile_hash = request.profile.hash().clone();
        let curve = self.fit(request.key, &profile_hash, fit);
        ShadowRow {
            key: request.key,
            profile_hash,
            decision: choose_bid(request, &curve, config, grid),
            winning_bid: None,
            outcome: None,
        }
    }
}

struct Pool {
    first_bid: u128,
    numerator: u128,
    weight: u128,
}

impl Pool {
    fn above(&self, other: &Self) -> bool {
        BigUint::from(self.numerator) * other.weight > BigUint::from(other.numerator) * self.weight
    }

    fn probability(&self) -> Probability {
        // The numerator is a weighted sum of values at most SCALE.
        Probability((self.numerator / self.weight) as u32)
    }
}

pub struct WinCurve<M: Mechanism> {
    key: BlockKey,
    profile_hash: ProfileHash,
    steps: BTreeMap<u128, Probability>,
    below: Probability,
    mechanism: PhantomData<M>,
}

impl<M: Mechanism> WinCurve<M> {
    pub fn probability(&self, bid: u128) -> Probability {
        self.steps
            .range(..=bid)
            .next_back()
            .map_or(self.below, |(_, p)| *p)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    pub profit: u128,
    pub gas_limit: u64,
    pub base_fee: u128,
}

pub struct Request<'a, M: Mechanism> {
    pub key: BlockKey,
    pub profile: &'a ChainProfile,
    pub candidate: Candidate,
    pub terms: M::Terms,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MechanismId {
    PriorityFee,
    BuilderBundle,
    OnchainAuction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bid<M: Mechanism> {
    /// Wei per gas for priority fees, total wei for bundles and auctions.
    pub amount: u128,
    pub total_bid_wei: u128,
    pub ev_numerator: u128,
    pub target_block: u64,
    pub inclusion_tip: Option<u128>,
    mechanism: PhantomData<M>,
}

impl<M: Mechanism> Bid<M> {
    pub fn mechanism(&self) -> MechanismId {
        M::ID
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Value {
    win_cost: u128,
    revenue: u128,
    cost: u128,
}

impl Value {
    /// Signed diagnostic value in units of 1/EV_DENOMINATOR wei.
    pub fn ev_numerator(self) -> num_bigint::BigInt {
        num_bigint::BigInt::from(self.revenue) - num_bigint::BigInt::from(self.cost)
    }
}

mod sealed {
    pub trait Sealed {}
}

pub trait Mechanism: sealed::Sealed {
    type Terms;
    const ID: MechanismId;

    #[doc(hidden)]
    fn fits_profile(profile: &ChainProfile, terms: &Self::Terms) -> bool;
    #[doc(hidden)]
    fn validate(candidate: &Candidate, terms: &Self::Terms) -> Result<(), BidError>;
    #[doc(hidden)]
    fn callback_floor(_: &Self::Terms) -> Option<u128> {
        None
    }
    #[doc(hidden)]
    fn fit_outcome(_: &Outcome) -> bool {
        true
    }
    #[doc(hidden)]
    fn total_bid(candidate: &Candidate, amount: u128) -> Result<u128, BidError>;
    #[doc(hidden)]
    fn inclusion_tip(terms: &Self::Terms, amount: u128) -> Option<u128>;
    fn value(
        candidate: &Candidate,
        terms: &Self::Terms,
        amount: u128,
        win: Probability,
    ) -> Result<Value, BidError>;
}

fn weighted(weight: u128, wei: u128) -> Result<u128, BidError> {
    weight.checked_mul(wei).ok_or(BidError::Overflow)
}

fn add(a: u128, b: u128) -> Result<u128, BidError> {
    a.checked_add(b).ok_or(BidError::Overflow)
}

fn gas_cost(gas: u64, price: u128) -> Result<u128, BidError> {
    tx_cost(GasBilling::Limit, gas, 0, price).map_err(|_| BidError::Overflow)
}

fn check_used(used: u64, candidate: &Candidate) -> Result<(), BidError> {
    if used == 0 || used > candidate.gas_limit {
        return Err(BidError::InvalidCandidate);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriorityFee;
impl sealed::Sealed for PriorityFee {}

pub enum PriorityTerms {
    Limit,
    Used { win: u64, revert: u64 },
}

impl Mechanism for PriorityFee {
    type Terms = PriorityTerms;
    const ID: MechanismId = MechanismId::PriorityFee;

    fn fits_profile(profile: &ChainProfile, terms: &Self::Terms) -> bool {
        matches!(
            (&profile.rules().gas_billing, terms),
            (glitch_chain::GasBilling::Limit {}, PriorityTerms::Limit)
                | (
                    glitch_chain::GasBilling::Used { .. },
                    PriorityTerms::Used { .. }
                )
        ) && profile
            .rules()
            .ordering
            .iter()
            .any(|o| matches!(o, Ordering::PriorityFee {}))
    }

    fn validate(candidate: &Candidate, terms: &Self::Terms) -> Result<(), BidError> {
        if let PriorityTerms::Used { win, revert } = *terms {
            check_used(win, candidate)?;
            check_used(revert, candidate)?;
        }
        Ok(())
    }

    fn total_bid(candidate: &Candidate, amount: u128) -> Result<u128, BidError> {
        gas_cost(candidate.gas_limit, amount)
    }

    fn inclusion_tip(_: &Self::Terms, amount: u128) -> Option<u128> {
        Some(amount)
    }

    fn value(
        c: &Candidate,
        terms: &Self::Terms,
        tip: u128,
        win: Probability,
    ) -> Result<Value, BidError> {
        Self::validate(c, terms)?;
        let price = add(c.base_fee, tip)?;
        let (win_gas, lose_gas) = match *terms {
            PriorityTerms::Limit => (c.gas_limit, c.gas_limit),
            PriorityTerms::Used { win, revert } => (win, revert),
        };
        let win_cost = gas_cost(win_gas, price)?;
        let win_weight = win.scaled() * SCALE;
        Ok(Value {
            win_cost,
            revenue: weighted(win_weight, c.profit)?,
            cost: add(
                weighted(win_weight, win_cost)?,
                weighted(EV_DENOMINATOR - win_weight, gas_cost(lose_gas, price)?)?,
            )?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuilderBundle;
impl sealed::Sealed for BuilderBundle {}

pub struct BundleTerms {
    pub used: u64,
}

impl Mechanism for BuilderBundle {
    type Terms = BundleTerms;
    const ID: MechanismId = MechanismId::BuilderBundle;

    fn fits_profile(profile: &ChainProfile, _: &Self::Terms) -> bool {
        matches!(
            profile.rules().gas_billing,
            glitch_chain::GasBilling::Used { .. }
        ) && profile
            .rules()
            .ordering
            .iter()
            .any(|o| matches!(o, Ordering::BuilderBundle { .. }))
    }

    fn validate(candidate: &Candidate, terms: &Self::Terms) -> Result<(), BidError> {
        check_used(terms.used, candidate)
    }

    fn total_bid(_: &Candidate, amount: u128) -> Result<u128, BidError> {
        Ok(amount)
    }

    fn inclusion_tip(_: &Self::Terms, _: u128) -> Option<u128> {
        None
    }

    fn value(
        c: &Candidate,
        terms: &Self::Terms,
        bid: u128,
        win: Probability,
    ) -> Result<Value, BidError> {
        Self::validate(c, terms)?;
        let win_cost = add(bid, gas_cost(terms.used, c.base_fee)?)?;
        let win_weight = win.scaled() * SCALE;
        Ok(Value {
            win_cost,
            revenue: weighted(win_weight, c.profit)?,
            cost: weighted(win_weight, win_cost)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnchainAuction;
impl sealed::Sealed for OnchainAuction {}

pub struct AuctionTerms {
    pub section: Probability,
    pub late: Probability,
    pub unsorted_success: Probability,
    pub floor_tip: u128,
    pub pay_on_fail: bool,
    pub min_out: u128,
    /// Expected enforced surplus after bid, before gas. The caller verifies the callback.
    pub callback_min_profit: u128,
}

impl<'a> Request<'a, OnchainAuction> {
    /// Weight the conditional sorted-placement probability by the leader's recent
    /// finalized sorting rate. With no observed sorting, use the priority model.
    pub fn with_observed_leader(
        mut self,
        history: &crate::placement::LeaderHistory,
    ) -> Result<Option<Self>, crate::placement::Error> {
        let rate = history.rate(self.key)?;
        if rate.sorted == 0 {
            return Ok(None);
        }
        self.terms.section = rate.weight(self.terms.section);
        Ok(Some(self))
    }
}

impl Mechanism for OnchainAuction {
    type Terms = AuctionTerms;
    const ID: MechanismId = MechanismId::OnchainAuction;

    fn fits_profile(profile: &ChainProfile, _: &Self::Terms) -> bool {
        profile
            .rules()
            .ordering
            .iter()
            .any(|o| matches!(o, Ordering::OnchainAuction { .. }))
    }

    fn validate(_: &Candidate, terms: &Self::Terms) -> Result<(), BidError> {
        if terms.pay_on_fail
            || terms.min_out == 0
            || terms.section.scaled() + terms.late.scaled() > SCALE
        {
            return Err(BidError::UnsafeAuction);
        }
        Ok(())
    }

    fn callback_floor(terms: &Self::Terms) -> Option<u128> {
        Some(terms.callback_min_profit)
    }

    fn fit_outcome(outcome: &Outcome) -> bool {
        matches!(outcome.placement, Some(Placement::Sorted { .. }))
    }

    fn total_bid(_: &Candidate, amount: u128) -> Result<u128, BidError> {
        Ok(amount)
    }

    fn inclusion_tip(terms: &Self::Terms, _: u128) -> Option<u128> {
        Some(terms.floor_tip)
    }

    fn value(
        c: &Candidate,
        terms: &Self::Terms,
        bid: u128,
        win: Probability,
    ) -> Result<Value, BidError> {
        Self::validate(c, terms)?;
        let win_weight = terms.section.scaled() * win.scaled();
        let late_weight = terms.late.scaled() * terms.unsorted_success.scaled();
        let base_cost = gas_cost(c.gas_limit, c.base_fee)?;
        Ok(Value {
            win_cost: add(
                bid,
                gas_cost(c.gas_limit, add(c.base_fee, terms.floor_tip)?)?,
            )?,
            revenue: weighted(win_weight, c.profit)?,
            cost: add(
                weighted(EV_DENOMINATOR, base_cost)?,
                weighted(win_weight + late_weight, bid)?,
            )?,
        })
    }
}

pub fn choose_bid<M: Mechanism>(
    request: &Request<'_, M>,
    curve: &WinCurve<M>,
    config: &BidConfig,
    grid: &[u128],
) -> Result<Option<Bid<M>>, BidError> {
    let c = &request.candidate;
    let rules = request.profile.rules();
    if curve.key != request.key
        || &curve.profile_hash != request.profile.hash()
        || request.key.chain != request.profile.chain_id()
        || !(rules.valid_from_block..=rules.valid_through_block).contains(&request.key.block)
        || c.gas_limit == 0
        || c.gas_limit > rules.limits.tx_gas
        || !M::fits_profile(request.profile, &request.terms)
    {
        return Err(BidError::InvalidCandidate);
    }
    M::validate(c, &request.terms)?;
    let callback_floor = M::callback_floor(&request.terms);
    if callback_floor.is_some_and(|floor| floor < config.min_profit) {
        return Err(BidError::UnsafeAuction);
    }
    let max_bid = weighted(config.max_bid_fraction.scaled(), c.profit)? / SCALE;
    let min_ev = weighted(EV_DENOMINATOR, config.min_ev)?;
    let mut best: Option<Bid<M>> = None;
    for &amount in grid {
        let total_bid_wei = M::total_bid(c, amount)?;
        if total_bid_wei > max_bid
            || callback_floor.is_some_and(|floor| c.profit - total_bid_wei < floor)
        {
            continue;
        }
        let value = M::value(c, &request.terms, amount, curve.probability(amount))?;
        let Some(ev) = value.revenue.checked_sub(value.cost) else {
            continue;
        };
        if ev <= min_ev
            || c.profit
                .checked_sub(value.win_cost)
                .is_none_or(|net| net < config.min_profit)
        {
            continue;
        }
        if best.as_ref().is_none_or(|bid| {
            (ev, std::cmp::Reverse(amount)) > (bid.ev_numerator, std::cmp::Reverse(bid.amount))
        }) {
            best = Some(Bid {
                amount,
                total_bid_wei,
                ev_numerator: ev,
                target_block: request.key.block,
                inclusion_tip: M::inclusion_tip(&request.terms, amount),
                mechanism: PhantomData,
            });
        }
    }
    Ok(best)
}
