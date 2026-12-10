//! Fork selection for normalized paper and unsigned shadow consumers.
//!
//! The stream adapter supplies permanent proposal IDs and block-end hashes.
//! The caller owns transport, snapshot freshness and canonical recovery reads.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};

use thiserror::Error;

use crate::chain_stream::{BlockId, Word};

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ForkError {
    #[error("proposal does not link to its declared parent and hash")]
    ParentBreak,
    #[error("proposal identity is unknown")]
    UnknownProposal,
    #[error("proposal identity or completion was repeated")]
    DuplicateProposal,
    #[error("proposal has no block-end hash")]
    IncompleteProposal,
    #[error("finalized proposal must first be selected and recovered")]
    FinalizationNeedsRecovery,
    #[error("fork switch would roll back more blocks than the profile permits")]
    ReorgTooDeep,
    #[error("proposal retention capacity exhausted")]
    Saturated,
    #[error("pinned state recovery failed")]
    RecoveryFailed,
    #[error("submission gate is closed")]
    GateClosed,
    #[error("intent basis is outside the active retained lineage")]
    InactiveBasis,
}

struct Proposal {
    parent: Word,
    number: u64,
    hash: Option<Word>,
}

pub struct ForkState<S> {
    staged: BTreeMap<Word, Proposal>,
    active: Vec<Word>,
    finalized: (Word, BlockId),
    state: S,
    gate: AtomicBool,
    halted: Option<ForkError>,
    max_depth: usize,
    capacity: usize,
}

impl<S> ForkState<S> {
    /// Initialize from a trusted finalized snapshot and validated profile limits.
    pub fn new(id: Word, block: BlockId, state: S, max_depth: usize, capacity: usize) -> Self {
        Self {
            staged: BTreeMap::new(),
            active: vec![id],
            finalized: (id, block),
            state,
            gate: AtomicBool::new(true),
            halted: None,
            max_depth,
            capacity,
        }
    }

    pub fn finalized(&self) -> BlockId {
        self.finalized.1
    }

    /// Return the exact basis to record alongside an intent derived from this state.
    pub fn state(&self) -> Option<(Word, &S)> {
        self.active
            .last()
            .copied()
            .filter(|_| self.gate.load(Ordering::Acquire))
            .map(|basis| (basis, &self.state))
    }

    pub fn close(&mut self) {
        self.gate.store(false, Ordering::Release);
    }

    /// Check before using an unsigned intent. Keep the check and handoff within
    /// the same owner of the stream state so a fork update cannot interleave.
    pub fn check_basis(&self, basis: Word) -> Result<(), ForkError> {
        if !self.gate.load(Ordering::Acquire) {
            return Err(ForkError::GateClosed);
        }
        if !self.active.contains(&basis) {
            return Err(ForkError::InactiveBasis);
        }
        Ok(())
    }

    pub fn propose(
        &mut self,
        id: Word,
        parent: Word,
        number: u64,
        parent_hash: Word,
    ) -> Result<(), ForkError> {
        self.check_halt()?;
        if id == self.finalized.0 || self.staged.contains_key(&id) {
            self.close();
            return Err(ForkError::DuplicateProposal);
        }
        if !self.block(parent).is_some_and(|block| {
            block.number.checked_add(1) == Some(number) && block.hash == parent_hash
        }) {
            self.close();
            return Err(ForkError::ParentBreak);
        }
        if self.staged.len() >= self.capacity {
            return self.halt(ForkError::Saturated);
        }
        self.staged.insert(
            id,
            Proposal {
                parent,
                number,
                hash: None,
            },
        );
        Ok(())
    }

    /// Apply a completed proposal only when it extends the active tip and the
    /// gate is open. Siblings retain metadata for recovery by block hash.
    pub fn complete(
        &mut self,
        id: Word,
        hash: Word,
        apply: impl FnOnce(&S) -> S,
    ) -> Result<(), ForkError> {
        self.check_halt()?;
        let Some(proposal) = self.staged.get_mut(&id) else {
            self.close();
            return Err(ForkError::UnknownProposal);
        };
        if proposal.hash.is_some() {
            self.close();
            return Err(ForkError::DuplicateProposal);
        }
        proposal.hash = Some(hash);
        if self.active.last() == Some(&proposal.parent) && self.gate.load(Ordering::Acquire) {
            self.state = apply(&self.state);
            self.active.push(id);
        }
        Ok(())
    }

    /// Rebuild the entire state at the selected block before publishing it.
    /// Returning None leaves the gate closed. The adapter supplies the pin reader.
    pub fn select(
        &mut self,
        id: Word,
        recover: impl FnOnce(BlockId) -> Option<S>,
    ) -> Result<(), ForkError> {
        self.check_halt()?;
        if self.gate.load(Ordering::Acquire) && self.active.contains(&id) {
            return Ok(());
        }
        self.close();
        let lineage = self.lineage(id)?;
        let shared = self
            .active
            .iter()
            .zip(&lineage)
            .take_while(|(a, b)| a == b)
            .count();
        if self.active.len() - shared > self.max_depth {
            return self.halt(ForkError::ReorgTooDeep);
        }
        let block = self.block(id).ok_or(ForkError::IncompleteProposal)?;
        self.state = recover(block).ok_or(ForkError::RecoveryFailed)?;
        self.active = lineage;
        self.gate.store(true, Ordering::Release);
        Ok(())
    }

    /// An inactive winner closes the gate and must be recovered before retrying.
    pub fn finalize(&mut self, id: Word) -> Result<(), ForkError> {
        self.check_halt()?;
        if !self.gate.load(Ordering::Acquire) {
            return Err(ForkError::GateClosed);
        }
        let Some(index) = self.active.iter().position(|active| *active == id) else {
            self.close();
            return Err(ForkError::FinalizationNeedsRecovery);
        };
        let block = self.block(id).ok_or(ForkError::IncompleteProposal)?;
        let mut ordered: Vec<_> = self.staged.iter().collect();
        ordered.sort_unstable_by_key(|(_, proposal)| proposal.number);
        let mut retained = BTreeSet::from([id]);
        for (&candidate, proposal) in ordered {
            if proposal.number > block.number && retained.contains(&proposal.parent) {
                retained.insert(candidate);
            }
        }
        self.staged
            .retain(|candidate, _| *candidate != id && retained.contains(candidate));
        self.active.drain(..index);
        self.finalized = (id, block);
        Ok(())
    }

    fn block(&self, id: Word) -> Option<BlockId> {
        if id == self.finalized.0 {
            return Some(self.finalized.1);
        }
        let proposal = self.staged.get(&id)?;
        Some(BlockId {
            number: proposal.number,
            hash: proposal.hash?,
        })
    }

    fn lineage(&self, mut id: Word) -> Result<Vec<Word>, ForkError> {
        let mut lineage = vec![id];
        while id != self.finalized.0 {
            id = self
                .staged
                .get(&id)
                .ok_or(ForkError::UnknownProposal)?
                .parent;
            lineage.push(id);
        }
        lineage.reverse();
        Ok(lineage)
    }

    fn check_halt(&self) -> Result<(), ForkError> {
        self.halted.map_or(Ok(()), Err)
    }

    fn halt(&mut self, error: ForkError) -> Result<(), ForkError> {
        self.close();
        self.halted = Some(error);
        Err(error)
    }
}

#[cfg(test)]
#[path = "fork_state_test.rs"]
mod tests;
