use glitch_chain::{ChainCatalog, Ordering, ProfileHash};

use crate::placement::{Hash, Placement, Section};

const SCHEDULE_TTL_US: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoundKey {
    pub chain: u64,
    pub block: u64,
    pub round: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledRound {
    pub target: RoundKey,
    pub leader: Hash,
    pub fetched_at_us: u64,
    pub auction_listed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaderTiming {
    pub target: RoundKey,
    pub leader: Hash,
    pub available_at_us: u64,
    pub estimated_seal_us: u64,
    pub rtt_us: u64,
    pub auction_intake_us: u64,
    pub priority_intake_us: u64,
    pub safety_margin_us: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cutoff {
    PriorityFallback,
    Priority { send_by_us: u64 },
    Auction { send_by_us: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forecast {
    target: RoundKey,
    leader: Hash,
    decision_us: u64,
    profile: ProfileHash,
    cutoff: Cutoff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Landed(Section),
    Missed,
    Reorged,
}

impl From<&Placement> for Outcome {
    fn from(placement: &Placement) -> Self {
        match placement {
            Placement::Landed { section, .. } => Self::Landed(*section),
            Placement::NotIncluded { .. } => Self::Missed,
            Placement::Reorged { .. } => Self::Reorged,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservedSend {
    pub target: RoundKey,
    pub leader: Hash,
    pub send_us: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub forecast: Forecast,
    pub observed: ObservedSend,
    pub sent_by_cutoff: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Evidence must match the target chain, block and round")]
    RoundMismatch,
    #[error("Leader timing and observed placement must match the forecast leader")]
    LeaderMismatch,
    #[error("Schedule and timing inputs must be available by the decision timestamp")]
    FutureInput,
    #[error("A fresh schedule requires a timing estimate for the target round")]
    MissingTiming,
    #[error("No validated chain profile covers the target block")]
    UnknownProfile,
    #[error("The chain profile must support priority or on-chain auction ordering")]
    UnsupportedOrdering,
    #[error("Timing deductions place the cutoff before the timestamp origin")]
    CutoffUnderflow,
    #[error("The observed send precedes the forecast decision")]
    SendBeforeDecision,
}

impl Forecast {
    pub fn new(
        catalog: &ChainCatalog,
        target: RoundKey,
        decision_us: u64,
        scheduled: ScheduledRound,
        timing: Option<LeaderTiming>,
    ) -> Result<Self, Error> {
        if target != scheduled.target {
            return Err(Error::RoundMismatch);
        }
        let age_us = decision_us
            .checked_sub(scheduled.fetched_at_us)
            .ok_or(Error::FutureInput)?;
        let profile = catalog
            .at(target.chain, target.block)
            .map_err(|_| Error::UnknownProfile)?;
        let ordering = &profile.rules().ordering;
        let supports_auction = ordering
            .iter()
            .any(|mode| matches!(mode, Ordering::OnchainAuction { .. }));
        if !supports_auction
            && !ordering
                .iter()
                .any(|mode| matches!(mode, Ordering::PriorityFee {}))
        {
            return Err(Error::UnsupportedOrdering);
        }

        let cutoff = if age_us >= SCHEDULE_TTL_US {
            Cutoff::PriorityFallback
        } else {
            let timing = timing.ok_or(Error::MissingTiming)?;
            if timing.target != target {
                return Err(Error::RoundMismatch);
            }
            if timing.leader != scheduled.leader {
                return Err(Error::LeaderMismatch);
            }
            if timing.available_at_us > decision_us {
                return Err(Error::FutureInput);
            }
            let auction = scheduled.auction_listed && supports_auction;
            let intake_us = if auction {
                timing.auction_intake_us
            } else {
                timing.priority_intake_us
            };
            let send_by_us = timing
                .estimated_seal_us
                .checked_sub(timing.rtt_us.div_ceil(2))
                .and_then(|cutoff| cutoff.checked_sub(intake_us))
                .and_then(|cutoff| cutoff.checked_sub(timing.safety_margin_us))
                .ok_or(Error::CutoffUnderflow)?;
            if auction {
                Cutoff::Auction { send_by_us }
            } else {
                Cutoff::Priority { send_by_us }
            }
        };
        Ok(Self {
            target,
            leader: scheduled.leader,
            decision_us,
            profile: profile.hash().clone(),
            cutoff,
        })
    }

    pub fn cutoff(&self) -> Cutoff {
        self.cutoff
    }

    pub fn profile(&self) -> &ProfileHash {
        &self.profile
    }

    pub fn compare(self, observed: ObservedSend) -> Result<Comparison, Error> {
        if observed.target != self.target {
            return Err(Error::RoundMismatch);
        }
        if self.cutoff != Cutoff::PriorityFallback && observed.leader != self.leader {
            return Err(Error::LeaderMismatch);
        }
        if observed.send_us < self.decision_us {
            return Err(Error::SendBeforeDecision);
        }
        let sent_by_cutoff = match self.cutoff {
            Cutoff::PriorityFallback => None,
            Cutoff::Priority { send_by_us } | Cutoff::Auction { send_by_us } => {
                Some(observed.send_us <= send_by_us)
            }
        };
        Ok(Comparison {
            forecast: self,
            observed,
            sent_by_cutoff,
        })
    }
}
