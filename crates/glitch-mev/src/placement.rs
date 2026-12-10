//! Offline placement from complete block evidence supplied by a chain reader.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    num::NonZeroU64,
    ops::Range,
};

use glitch_chain::{AuctionSection, ChainCatalog, Ordering};

use crate::bid::{BlockKey, Placement as BidPlacement, Probability};

pub type Hash = [u8; 32];
pub type Address = [u8; 20];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockId {
    pub chain: u64,
    pub height: u64,
    pub hash: Hash,
    pub parent: Hash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transaction {
    pub hash: Hash,
    pub sender: Address,
    pub nonce: u64,
    pub contract: Option<Address>,
    pub system: bool,
    /// Effective priority fee per gas in this block, after applying the base fee and cap.
    pub tip: u128,
    /// Bid decoded by the reader from an actual auction call. A transfer to the handler has none.
    pub bid: Option<u128>,
}

pub struct Block<'a> {
    pub id: BlockId,
    /// Finality attestation from the offline evidence source.
    pub finalized: bool,
    pub leader: Hash,
    pub listed_as_auction: bool,
    /// Complete transactions in canonical order, including system transactions.
    pub transactions: &'a [Transaction],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    AuctionSorted { rank: u32 },
    AfterAuction,
    PriorityOrdered,
    Bundle { contiguous_with_target: bool },
    Fcfs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingReason {
    Missing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Placement {
    NotIncluded {
        reason: MissingReason,
    },
    Reorged {
        seen_in: BlockId,
    },
    Landed {
        index: u32,
        section: Section,
        ahead: Vec<Transaction>,
        backrun: Option<Backrun>,
    },
}

impl Placement {
    /// Project finalized evidence onto the existing bid fitting labels.
    pub fn bid_placement(&self) -> Option<BidPlacement> {
        let Self::Landed { index, section, .. } = self else {
            return None;
        };
        let position = u64::from(*index);
        Some(match section {
            Section::AuctionSorted { .. } => BidPlacement::Sorted { position },
            Section::AfterAuction => BidPlacement::Late { position },
            _ => BidPlacement::Other { position },
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Backrun {
    /// Negative when our transaction preceded the target.
    pub distance: i64,
    /// Canonical order, excluding both endpoints.
    pub between: Vec<Transaction>,
}

pub struct Attempt {
    pub transaction: Hash,
    pub target: Option<Hash>,
    /// Whether this attempt used a builder bundle. Adjacency alone does not prove bundling.
    pub bundle: bool,
    /// Identified by independent opportunity attribution, such as a decoded trace.
    /// The classifier attaches details only if the hash appears in the finalized block.
    pub attributed_winner: Option<Hash>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub placement: Placement,
    pub missed_winner: Option<Transaction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Placement requires a finalized block")]
    NotFinalized,
    #[error("No profile covers the chain and block")]
    UnknownProfile,
    #[error("Block transactions are malformed")]
    InvalidTransactions,
    #[error("Unsupported or ambiguous auction configuration")]
    UnsupportedAuction,
    #[error("The supplied losing proposal is not a sibling of the finalized block")]
    InvalidSibling,
    #[error("The attempt has an invalid target or bundle mechanism")]
    InvalidAttempt,
    #[error("The profile provides no applicable ordering mechanism")]
    UnknownOrdering,
    #[error("Finalized leader observations must advance in height per chain")]
    NonIncreasingHeight,
}

pub struct FinalizedPlacement<'a> {
    block: &'a Block<'a>,
    auction: Option<Range<usize>>,
    handler: Option<Address>,
    ordering: &'a [Ordering],
}

impl<'a> FinalizedPlacement<'a> {
    pub fn new(block: &'a Block<'a>, catalog: &'a ChainCatalog) -> Result<Self, Error> {
        if !block.finalized {
            return Err(Error::NotFinalized);
        }
        let profile = catalog
            .at(block.id.chain, block.id.height)
            .map_err(|_| Error::UnknownProfile)?;
        validate_transactions(block.transactions)?;
        let ordering = &profile.rules().ordering;
        let mut handler = None;
        for mechanism in ordering {
            if let Ordering::OnchainAuction {
                handler: address,
                section,
            } = mechanism
            {
                if handler.is_some() || !matches!(section, AuctionSection::BeforePublic) {
                    return Err(Error::UnsupportedAuction);
                }
                let mut decoded = [0; 20];
                let address = address
                    .strip_prefix("0x")
                    .ok_or(Error::UnsupportedAuction)?;
                hex::decode_to_slice(address, &mut decoded)
                    .map_err(|_| Error::UnsupportedAuction)?;
                handler = Some(decoded);
            }
        }
        Ok(Self {
            block,
            auction: handler.and_then(|address| auction_section(block.transactions, address)),
            handler,
            ordering,
        })
    }

    /// Classify an attempt against its expected inclusion block after finality.
    /// The caller must wait for its inclusion deadline before interpreting a missing
    /// result as terminal, and reconcile attempts spanning several heights across all of them.
    pub fn classify(
        &self,
        attempt: &Attempt,
        losing_siblings: &[Block<'_>],
    ) -> Result<Report, Error> {
        if attempt.target == Some(attempt.transaction)
            || (attempt.bundle
                && !self
                    .ordering
                    .iter()
                    .any(|mode| matches!(mode, Ordering::BuilderBundle { .. })))
        {
            return Err(Error::InvalidAttempt);
        }
        for sibling in losing_siblings {
            let id = self.block.id;
            if sibling.finalized
                || sibling.id.chain != id.chain
                || sibling.id.height != id.height
                || sibling.id.parent != id.parent
                || sibling.id.hash == id.hash
            {
                return Err(Error::InvalidSibling);
            }
            validate_transactions(sibling.transactions)?;
        }
        let txs = self.block.transactions;
        let index = txs.iter().position(|tx| tx.hash == attempt.transaction);
        let placement = match index {
            Some(index) => self.landed(index, attempt)?,
            None => losing_siblings
                .iter()
                .find(|sibling| {
                    sibling
                        .transactions
                        .iter()
                        .any(|tx| tx.hash == attempt.transaction)
                })
                .map_or(
                    Placement::NotIncluded {
                        reason: MissingReason::Missing,
                    },
                    |sibling| Placement::Reorged {
                        seen_in: sibling.id,
                    },
                ),
        };
        let missed_winner = attempt
            .attributed_winner
            .filter(|hash| *hash != attempt.transaction)
            .and_then(|hash| txs.iter().find(|tx| tx.hash == hash && !tx.system))
            .copied();
        Ok(Report {
            placement,
            missed_winner,
        })
    }

    fn landed(&self, index: usize, attempt: &Attempt) -> Result<Placement, Error> {
        let txs = self.block.transactions;
        let (ahead, rest) = txs.split_at(index);
        let tx = rest.first().ok_or(Error::InvalidTransactions)?;
        if tx.system {
            return Err(Error::InvalidTransactions);
        }
        let backrun = attempt
            .target
            .and_then(|hash| txs.iter().position(|tx| tx.hash == hash && !tx.system))
            .and_then(|target_index| {
                let between = txs.get(index.min(target_index) + 1..index.max(target_index))?;
                Some(Backrun {
                    distance: index as i64 - target_index as i64,
                    between: between.to_vec(),
                })
            });
        let section = if attempt.bundle {
            Section::Bundle {
                contiguous_with_target: backrun
                    .as_ref()
                    .is_some_and(|backrun| backrun.distance == 1),
            }
        } else {
            match &self.auction {
                Some(run) if run.contains(&index) => Section::AuctionSorted {
                    rank: (index - run.start) as u32,
                },
                Some(run)
                    if index >= run.end && tx.contract == self.handler && tx.bid.is_some() =>
                {
                    Section::AfterAuction
                }
                _ => self.fallback()?,
            }
        };
        Ok(Placement::Landed {
            index: index as u32,
            section,
            ahead: ahead.iter().filter(|tx| !tx.system).copied().collect(),
            backrun,
        })
    }

    fn fallback(&self) -> Result<Section, Error> {
        for mode in self.ordering {
            match mode {
                Ordering::PriorityFee {} | Ordering::OnchainAuction { .. } => {
                    return Ok(Section::PriorityOrdered);
                }
                Ordering::Fcfs {} => return Ok(Section::Fcfs),
                Ordering::BuilderBundle { .. } => {}
            }
        }
        Err(Error::UnknownOrdering)
    }
}

fn validate_transactions(txs: &[Transaction]) -> Result<(), Error> {
    let mut hashes = BTreeSet::new();
    let mut nonces = BTreeMap::new();
    if u32::try_from(txs.len()).is_err() {
        return Err(Error::InvalidTransactions);
    }
    for tx in txs {
        if !hashes.insert(tx.hash)
            || (!tx.system
                && nonces
                    .insert(tx.sender, tx.nonce)
                    .is_some_and(|nonce| nonce >= tx.nonce))
        {
            return Err(Error::InvalidTransactions);
        }
    }
    Ok(())
}

fn auction_section(txs: &[Transaction], handler: Address) -> Option<Range<usize>> {
    let start = txs.iter().position(|tx| !tx.system)?;
    let len = txs
        .get(start..)?
        .iter()
        .take_while(|tx| !tx.system && tx.contract == Some(handler) && tx.bid.is_some())
        .count();
    let end = start + len;
    let run = txs.get(start..end)?;
    let lowest_tip = run.iter().map(|tx| tx.tip).min()?;
    let mut senders = BTreeSet::new();
    let tip_inversion = txs
        .get(end..)?
        .iter()
        .filter(|tx| !tx.system && senders.insert(tx.sender))
        .any(|tx| tx.tip > lowest_tip);
    (tip_inversion && bids_in_order(run)).then_some(start..end)
}

fn bids_in_order(run: &[Transaction]) -> bool {
    let mut bids = BTreeMap::<_, VecDeque<_>>::new();
    for tx in run {
        bids.entry(tx.sender).or_default().push_back(tx.bid);
    }
    // A sender's next bid only becomes eligible after its preceding nonce is placed.
    let mut available: BTreeSet<_> = bids
        .iter()
        .filter_map(|(sender, queue)| Some((*queue.front()?, *sender)))
        .collect();
    for tx in run {
        if available.last().is_none_or(|(bid, _)| *bid != tx.bid)
            || !available.remove(&(tx.bid, tx.sender))
        {
            return false;
        }
        let Some(queue) = bids.get_mut(&tx.sender) else {
            return false;
        };
        let _placed = queue.pop_front();
        if let Some(next) = queue.front() {
            available.insert((*next, tx.sender));
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaderObservation {
    pub height: u64,
    pub leader: Hash,
    pub listed_as_auction: bool,
    pub observed_sorted_section: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LeaderRate {
    pub samples: usize,
    pub listed: usize,
    pub sorted: usize,
}

impl LeaderRate {
    pub(crate) fn weight(&self, conditional: Probability) -> Probability {
        if self.samples == 0 {
            return Probability::ZERO;
        }
        let ppm = u128::from(conditional.ppm()) * self.sorted as u128 / self.samples as u128;
        Probability::new(ppm as u32).unwrap_or(Probability::ZERO)
    }
}

/// A rolling height window per chain. Query forward from the latest observed height.
pub struct LeaderHistory {
    blocks: NonZeroU64,
    chains: BTreeMap<u64, VecDeque<LeaderObservation>>,
}

impl LeaderHistory {
    pub fn new(blocks: NonZeroU64) -> Self {
        Self {
            blocks,
            chains: BTreeMap::new(),
        }
    }

    pub fn record(&mut self, evidence: &FinalizedPlacement<'_>) -> Result<(), Error> {
        let block = evidence.block;
        let rows = self.chains.entry(block.id.chain).or_default();
        if rows.back().is_some_and(|row| row.height >= block.id.height) {
            return Err(Error::NonIncreasingHeight);
        }
        while rows
            .front()
            .is_some_and(|row| block.id.height - row.height >= self.blocks.get())
        {
            let _expired = rows.pop_front();
        }
        rows.push_back(LeaderObservation {
            height: block.id.height,
            leader: block.leader,
            listed_as_auction: block.listed_as_auction,
            observed_sorted_section: evidence.auction.is_some(),
        });
        Ok(())
    }

    pub fn rate(&self, next: BlockKey) -> Result<LeaderRate, Error> {
        let Some(rows) = self.chains.get(&next.chain) else {
            return Ok(LeaderRate::default());
        };
        if rows.back().is_some_and(|row| row.height >= next.block) {
            return Err(Error::NonIncreasingHeight);
        }
        let mut rate = LeaderRate::default();
        for row in rows
            .iter()
            .rev()
            .take_while(|row| next.block - row.height <= self.blocks.get())
        {
            if row.leader == next.actor {
                rate.samples += 1;
                rate.listed += usize::from(row.listed_as_auction);
                rate.sorted += usize::from(row.observed_sorted_section);
            }
        }
        Ok(rate)
    }
}
