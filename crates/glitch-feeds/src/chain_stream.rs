//! Deterministic consumer for normalized node-local execution descriptors.
//!
//! The transport owns payload retention and must report loss through
//! [ChainStream::transport_failed]. Outputs are speculative and must be
//! discarded when the consumer halts.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

pub type Address = [u8; 20];
pub type Word = [u8; 32];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockId {
    pub number: u64,
    pub hash: Word,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceKind {
    SharedMemory,
    Ipc,
}

/// The transport supplies the first sequence at the retained snapshot's start.
#[derive(Clone, Copy, Debug)]
pub struct RetainedStart {
    pub kind: SourceKind,
    pub block: BlockId,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug)]
pub enum MutationKind {
    /// Only normalized, pure balance deltas may use this variant.
    BalanceDelta,
    Log,
    StorageWrite {
        account: Address,
        slot: Word,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct MutationDescriptor {
    pub tx_index: u32,
    pub record_index: u32,
    pub pool: Address,
    pub kind: MutationKind,
}

pub const fn exec_pos(tx_index: u32, record_index: u32) -> u64 {
    ((tx_index as u64) << 32) | record_index as u64
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TxStatus {
    Committed,
    Reverted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Completion {
    pub tx_index: u32,
    pub sender: Address,
    pub nonce_after: u64,
    pub balance_after: Word,
    pub status: TxStatus,
}

#[derive(Clone, Copy, Debug)]
pub enum Record {
    BlockStart { block: BlockId, parent_hash: Word },
    Mutation(MutationDescriptor),
    TxComplete(Completion),
    BlockEnd { block: BlockId, tx_count: u32 },
}

#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum StreamError {
    #[error("declared execution source is unavailable")]
    MissingSource,
    #[error("snapshot block start is no longer retained")]
    SnapshotUnavailable,
    #[error("execution descriptor sequence is discontinuous")]
    Sequence,
    #[error("unexpected block lifecycle record")]
    BlockLifecycle,
    #[error("duplicate, late, or incomplete transaction records")]
    TransactionLifecycle,
    #[error("execution payload was lost or invalid")]
    Payload,
    #[error("execution consumer capacity was exhausted")]
    Saturated,
    #[error("execution stream disconnected")]
    Disconnected,
}

#[derive(Debug)]
pub struct Mutation<P> {
    pub descriptor: MutationDescriptor,
    pub payload: P,
}

#[derive(Debug)]
pub enum Update<P> {
    None,
    Transaction {
        block: BlockId,
        mutations: Vec<Mutation<P>>,
        newly_dirty: BTreeSet<Address>,
        lane: Option<Completion>,
    },
    BlockEnded {
        block: BlockId,
        /// Rebuild these pools using this exact block hash before searching on them.
        dirty_pools: BTreeSet<Address>,
    },
}

#[derive(Default)]
struct PoolOrder {
    highest: u32,
    highest_noncommuting: Option<u32>,
}

impl PoolOrder {
    fn observe(&mut self, descriptor: MutationDescriptor) -> bool {
        let index = descriptor.tx_index;
        let noncommuting = !matches!(descriptor.kind, MutationKind::BalanceDelta);
        let conflicts = (noncommuting && index < self.highest)
            || self.highest_noncommuting.is_some_and(|prior| index < prior);
        self.highest = self.highest.max(index);
        if noncommuting {
            self.highest_noncommuting = self.highest_noncommuting.max(Some(index));
        }
        conflicts
    }
}

struct Block<P> {
    id: BlockId,
    pending: BTreeMap<u32, BTreeMap<u32, Mutation<P>>>,
    completed: BTreeSet<u32>,
    pools: BTreeMap<Address, PoolOrder>,
    records: usize,
}

pub struct ChainStream<P> {
    snapshot: BlockId,
    last_end: Option<BlockId>,
    next_sequence: u64,
    active: Option<Block<P>>,
    tracked_lanes: BTreeSet<Address>,
    storage_slots: BTreeSet<(Address, Word)>,
    max_block_records: usize,
    dirty_pools: BTreeSet<Address>,
    halted: Option<StreamError>,
}

impl<P> ChainStream<P> {
    /// The caller must take all initial reads against the same pinned block.
    /// Missing or mismatched sources fail before a replay can publish updates.
    pub fn from_snapshot(
        declared: SourceKind,
        retained: Option<RetainedStart>,
        snapshot: BlockId,
        tracked_lanes: BTreeSet<Address>,
        storage_slots: BTreeSet<(Address, Word)>,
        max_block_records: usize,
    ) -> Result<Self, StreamError> {
        let retained = retained
            .filter(|start| start.kind == declared)
            .ok_or(StreamError::MissingSource)?;
        if retained.block != snapshot {
            return Err(StreamError::SnapshotUnavailable);
        }
        Ok(Self {
            snapshot,
            last_end: None,
            next_sequence: retained.sequence,
            active: None,
            tracked_lanes,
            storage_slots,
            max_block_records,
            dirty_pools: BTreeSet::new(),
            halted: None,
        })
    }

    pub fn is_ready(&self) -> bool {
        self.last_end.is_some() && self.halted.is_none()
    }

    pub fn is_pool_ready(&self, pool: Address) -> bool {
        self.is_ready() && !self.dirty_pools.contains(&pool)
    }

    /// Call after installing a read pinned to the latest completed block.
    /// Once the next block starts that pin is too old to repair the pool.
    pub fn acknowledge_rebuild(&mut self, pool: Address, pin: BlockId) -> bool {
        self.is_ready()
            && self.active.is_none()
            && self.last_end == Some(pin)
            && self.dirty_pools.remove(&pool)
    }

    /// Report disconnect, queue saturation, or payload loss even if no further
    /// descriptors can be delivered. A halt is sticky for this consumer.
    pub fn transport_failed(&mut self, error: StreamError) -> StreamError {
        self.active = None;
        *self.halted.get_or_insert(error)
    }

    /// Idle requires no call and does not advance the sequence. `decode` is
    /// invoked only for retained mutations after descriptor filtering.
    pub fn ingest(
        &mut self,
        sequence: u64,
        record: Record,
        decode: impl FnOnce() -> Option<P>,
    ) -> Result<Update<P>, StreamError> {
        if let Some(error) = self.halted {
            return Err(error);
        }
        self.ingest_record(sequence, record, decode)
            .map_err(|error| self.transport_failed(error))
    }

    fn ingest_record(
        &mut self,
        sequence: u64,
        record: Record,
        decode: impl FnOnce() -> Option<P>,
    ) -> Result<Update<P>, StreamError> {
        if sequence != self.next_sequence {
            return Err(StreamError::Sequence);
        }
        self.next_sequence = sequence.checked_add(1).ok_or(StreamError::Sequence)?;

        if let Record::BlockStart { block, parent_hash } = record {
            let links = self.last_end.map_or(block == self.snapshot, |previous| {
                previous.number.checked_add(1) == Some(block.number) && previous.hash == parent_hash
            });
            if self.active.is_some() || !links {
                return Err(StreamError::BlockLifecycle);
            }
            self.active = Some(Block {
                id: block,
                pending: BTreeMap::new(),
                completed: BTreeSet::new(),
                pools: BTreeMap::new(),
                records: 0,
            });
            return Ok(Update::None);
        }

        let block = self.active.as_mut().ok_or(StreamError::BlockLifecycle)?;
        let replaying_snapshot = self.last_end.is_none();
        if let Record::BlockEnd {
            block: end,
            tx_count,
        } = record
        {
            if end != block.id {
                return Err(StreamError::BlockLifecycle);
            }
            if !block.pending.is_empty()
                || block.completed.len() != tx_count as usize
                || block
                    .completed
                    .last()
                    .is_some_and(|&index| index >= tx_count)
            {
                return Err(StreamError::TransactionLifecycle);
            }
            self.active = None;
            self.last_end = Some(end);
            return Ok(if replaying_snapshot {
                Update::None
            } else {
                Update::BlockEnded {
                    block: end,
                    dirty_pools: self.dirty_pools.clone(),
                }
            });
        }

        if block.records >= self.max_block_records {
            return Err(StreamError::Saturated);
        }
        block.records += 1;
        match record {
            Record::Mutation(descriptor) => {
                if block.completed.contains(&descriptor.tx_index) {
                    return Err(StreamError::TransactionLifecycle);
                }
                let pending = block.pending.entry(descriptor.tx_index).or_default();
                if let MutationKind::StorageWrite { account, slot } = descriptor.kind
                    && !self.storage_slots.contains(&(account, slot))
                {
                    return Ok(Update::None);
                }
                if pending.contains_key(&descriptor.record_index) {
                    return Err(StreamError::TransactionLifecycle);
                }
                let payload = decode().ok_or(StreamError::Payload)?;
                pending.insert(
                    descriptor.record_index,
                    Mutation {
                        descriptor,
                        payload,
                    },
                );
                Ok(Update::None)
            }
            Record::TxComplete(completion) => {
                if !block.completed.insert(completion.tx_index) {
                    return Err(StreamError::TransactionLifecycle);
                }
                let pending = block.pending.remove(&completion.tx_index);
                if replaying_snapshot {
                    return Ok(Update::None);
                }
                let mut newly_dirty = BTreeSet::new();
                let mut mutations = Vec::new();
                if completion.status == TxStatus::Committed {
                    for mutation in pending.into_iter().flatten().map(|(_, mutation)| mutation) {
                        let descriptor = mutation.descriptor;
                        let order = block.pools.entry(descriptor.pool).or_default();
                        if order.observe(descriptor) && self.dirty_pools.insert(descriptor.pool) {
                            newly_dirty.insert(descriptor.pool);
                        }
                        if !self.dirty_pools.contains(&descriptor.pool) {
                            mutations.push(mutation);
                        }
                    }
                    mutations.retain(|mutation| !newly_dirty.contains(&mutation.descriptor.pool));
                }
                Ok(Update::Transaction {
                    block: block.id,
                    mutations,
                    newly_dirty,
                    lane: self
                        .tracked_lanes
                        .contains(&completion.sender)
                        .then_some(completion),
                })
            }
            Record::BlockStart { .. } | Record::BlockEnd { .. } => Err(StreamError::BlockLifecycle),
        }
    }
}

#[cfg(test)]
#[path = "chain_stream_test.rs"]
mod tests;
