use super::*;

const SNAPSHOT: BlockId = BlockId {
    number: 10,
    hash: [10; 32],
};
const NEXT: BlockId = BlockId {
    number: 11,
    hash: [11; 32],
};
const POOL: Address = [1; 20];
const LANE: Address = [2; 20];

struct Fixture {
    stream: ChainStream<u8>,
    sequence: u64,
}

impl Fixture {
    fn new(limit: usize) -> Result<Self, StreamError> {
        Ok(Self {
            stream: ChainStream::from_snapshot(
                SourceKind::Ipc,
                Some(RetainedStart {
                    kind: SourceKind::Ipc,
                    block: SNAPSHOT,
                    sequence: 20,
                }),
                SNAPSHOT,
                BTreeSet::from([LANE]),
                BTreeSet::from([(POOL, [8; 32])]),
                limit,
            )?,
            sequence: 20,
        })
    }

    fn send(&mut self, record: Record) -> Result<Update<u8>, StreamError> {
        self.send_with(record, || Some(1))
    }

    fn send_with(
        &mut self,
        record: Record,
        decode: impl FnOnce() -> Option<u8>,
    ) -> Result<Update<u8>, StreamError> {
        let sequence = self.sequence;
        self.sequence += 1;
        self.stream.ingest(sequence, record, decode)
    }

    fn active(limit: usize) -> Result<Self, StreamError> {
        let mut fixture = Self::new(limit)?;
        assert!(!fixture.stream.is_ready());
        assert!(matches!(
            fixture.send(start(SNAPSHOT, [9; 32]))?,
            Update::None
        ));
        assert!(matches!(
            fixture.send(mutation(0, 0, MutationKind::Log))?,
            Update::None
        ));
        assert!(matches!(
            fixture.send(complete(0, TxStatus::Committed))?,
            Update::None
        ));
        assert!(matches!(fixture.send(end(SNAPSHOT, 1))?, Update::None));
        assert!(fixture.stream.is_ready());
        assert!(matches!(
            fixture.send(start(NEXT, SNAPSHOT.hash))?,
            Update::None
        ));
        Ok(fixture)
    }
}

fn start(block: BlockId, parent_hash: Word) -> Record {
    Record::BlockStart { block, parent_hash }
}

fn end(block: BlockId, tx_count: u32) -> Record {
    Record::BlockEnd { block, tx_count }
}

fn mutation(tx_index: u32, record_index: u32, kind: MutationKind) -> Record {
    Record::Mutation(MutationDescriptor {
        pool: POOL,
        tx_index,
        record_index,
        kind,
    })
}

fn complete(tx_index: u32, status: TxStatus) -> Record {
    Record::TxComplete(Completion {
        tx_index,
        sender: LANE,
        nonce_after: 7,
        balance_after: [4; 32],
        status,
    })
}

#[test]
fn interleaved_deltas_publish_only_at_completion_in_record_order() -> Result<(), StreamError> {
    let mut fixture = Fixture::active(5)?;
    for (tx, record) in [(0, 4), (1, 0), (0, 1)] {
        assert!(matches!(
            fixture.send(mutation(tx, record, MutationKind::BalanceDelta))?,
            Update::None
        ));
    }
    assert!(matches!(
        fixture.send(complete(1, TxStatus::Committed))?,
        Update::Transaction { mutations, ref newly_dirty, .. }
            if mutations.len() == 1 && newly_dirty.is_empty()
    ));
    assert!(matches!(
        fixture.send(complete(0, TxStatus::Committed))?,
        Update::Transaction { mutations, ref newly_dirty, .. }
            if mutations.iter().map(|m| exec_pos(m.descriptor.tx_index, m.descriptor.record_index))
                .eq([1, 4]) && newly_dirty.is_empty()
    ));
    assert!(
        matches!(fixture.send(end(NEXT, 2))?, Update::BlockEnded { dirty_pools, .. } if dirty_pools.is_empty())
    );
    Ok(())
}

#[test]
fn inverted_noncommuting_pair_requires_exact_pinned_rebuild() -> Result<(), StreamError> {
    for (high, low) in [
        (MutationKind::Log, MutationKind::BalanceDelta),
        (MutationKind::BalanceDelta, MutationKind::Log),
    ] {
        let mut fixture = Fixture::active(4)?;
        let _update = fixture.send(mutation(1, 0, high))?;
        let _update = fixture.send(complete(1, TxStatus::Committed))?;
        let _update = fixture.send(mutation(0, 0, low))?;
        assert!(matches!(
            fixture.send(complete(0, TxStatus::Committed))?,
            Update::Transaction { mutations, newly_dirty, .. }
                if mutations.is_empty() && newly_dirty == BTreeSet::from([POOL])
        ));
        assert!(!fixture.stream.is_pool_ready(POOL));
        assert!(!fixture.stream.acknowledge_rebuild(POOL, NEXT));
        assert!(
            matches!(fixture.send(end(NEXT, 2))?, Update::BlockEnded { dirty_pools, .. } if dirty_pools.contains(&POOL))
        );
        assert!(!fixture.stream.acknowledge_rebuild(POOL, SNAPSHOT));
        assert!(fixture.stream.acknowledge_rebuild(POOL, NEXT));
        assert!(fixture.stream.is_pool_ready(POOL));
    }
    Ok(())
}

#[test]
fn reverted_transaction_keeps_only_tracked_sender_landing_state() -> Result<(), StreamError> {
    let mut fixture = Fixture::active(3)?;
    let _update = fixture.send(mutation(0, 0, MutationKind::Log))?;
    let completion = complete(0, TxStatus::Reverted);
    assert!(matches!(
        fixture.send(completion)?,
        Update::Transaction { mutations, lane: Some(lane), .. }
            if mutations.is_empty() && matches!(completion, Record::TxComplete(expected) if lane == expected)
    ));
    Ok(())
}

#[test]
fn storage_allowlist_filters_account_and_slot_before_decode() -> Result<(), StreamError> {
    let mut fixture = Fixture::active(4)?;
    for (index, account, slot) in [(0, POOL, [9; 32]), (1, LANE, [8; 32])] {
        assert!(matches!(
            fixture.send_with(
                mutation(0, index, MutationKind::StorageWrite { account, slot }),
                || None
            )?,
            Update::None
        ));
    }
    let _update = fixture.send(mutation(
        0,
        2,
        MutationKind::StorageWrite {
            account: POOL,
            slot: [8; 32],
        },
    ))?;
    assert!(matches!(
        fixture.send(complete(0, TxStatus::Committed))?,
        Update::Transaction { mutations, .. }
            if mutations.len() == 1 && mutations.first().is_some_and(|m| m.descriptor.record_index == 2)
    ));
    Ok(())
}

#[test]
fn missing_source_cannot_fall_back() {
    for retained in [
        None,
        Some(RetainedStart {
            kind: SourceKind::SharedMemory,
            block: SNAPSHOT,
            sequence: 20,
        }),
    ] {
        assert!(matches!(
            ChainStream::<u8>::from_snapshot(
                SourceKind::Ipc,
                retained,
                SNAPSHOT,
                BTreeSet::new(),
                BTreeSet::new(),
                4
            ),
            Err(StreamError::MissingSource)
        ));
    }
}

#[test]
fn idle_preserves_cursor_but_sequence_gap_halts_permanently() -> Result<(), StreamError> {
    let mut fixture = Fixture::active(4)?;
    assert!(fixture.stream.is_ready());
    let _update = fixture.send(complete(0, TxStatus::Committed))?;
    fixture.sequence += 1;
    assert!(matches!(
        fixture.send(end(NEXT, 1)),
        Err(StreamError::Sequence)
    ));
    assert!(!fixture.stream.is_ready());
    assert!(matches!(
        fixture.send(end(NEXT, 1)),
        Err(StreamError::Sequence)
    ));
    Ok(())
}

#[test]
fn incomplete_blocks_and_transactions_halt() -> Result<(), StreamError> {
    let mut fixture = Fixture::active(4)?;
    let _update = fixture.send(mutation(0, 0, MutationKind::Log))?;
    assert!(matches!(
        fixture.send(end(NEXT, 1)),
        Err(StreamError::TransactionLifecycle)
    ));
    let mut fixture = Fixture::active(4)?;
    assert!(matches!(
        fixture.send(start(NEXT, SNAPSHOT.hash)),
        Err(StreamError::BlockLifecycle)
    ));
    let mut fixture = Fixture::active(4)?;
    let _update = fixture.send(complete(1, TxStatus::Committed))?;
    assert!(matches!(
        fixture.send(end(NEXT, 1)),
        Err(StreamError::TransactionLifecycle)
    ));
    Ok(())
}

#[test]
fn payload_loss_saturation_and_disconnect_close_readiness() -> Result<(), StreamError> {
    let mut fixture = Fixture::active(2)?;
    assert!(matches!(
        fixture.send_with(mutation(0, 0, MutationKind::Log), || None),
        Err(StreamError::Payload)
    ));
    assert!(!fixture.stream.is_ready());

    let mut fixture = Fixture::active(2)?;
    let _update = fixture.send(mutation(0, 0, MutationKind::Log))?;
    let _update = fixture.send(mutation(0, 1, MutationKind::Log))?;
    assert!(matches!(
        fixture.send(complete(0, TxStatus::Committed)),
        Err(StreamError::Saturated)
    ));
    assert!(!fixture.stream.is_ready());

    let mut fixture = Fixture::active(2)?;
    assert_eq!(
        fixture.stream.transport_failed(StreamError::Disconnected),
        StreamError::Disconnected
    );
    assert!(!fixture.stream.is_ready());
    assert!(matches!(
        fixture.send(end(NEXT, 0)),
        Err(StreamError::Disconnected)
    ));
    Ok(())
}

#[test]
fn dirty_pool_stays_unavailable_across_blocks_without_rebuild() -> Result<(), StreamError> {
    let mut fixture = Fixture::active(4)?;
    let _update = fixture.send(mutation(1, 0, MutationKind::Log))?;
    let _update = fixture.send(complete(1, TxStatus::Committed))?;
    let _update = fixture.send(mutation(0, 0, MutationKind::Log))?;
    let _update = fixture.send(complete(0, TxStatus::Committed))?;
    let _update = fixture.send(end(NEXT, 2))?;
    let later = BlockId {
        number: 12,
        hash: [12; 32],
    };
    let _update = fixture.send(start(later, NEXT.hash))?;
    let _update = fixture.send(mutation(0, 0, MutationKind::BalanceDelta))?;
    assert!(matches!(
        fixture.send(complete(0, TxStatus::Committed))?,
        Update::Transaction { mutations, .. } if mutations.is_empty()
    ));
    assert!(matches!(
        fixture.send(end(later, 1))?,
        Update::BlockEnded { dirty_pools, .. } if dirty_pools.contains(&POOL)
    ));
    assert!(!fixture.stream.acknowledge_rebuild(POOL, NEXT));
    assert!(fixture.stream.acknowledge_rebuild(POOL, later));
    Ok(())
}

#[test]
fn rejects_stale_anchor_and_wrong_parent() -> Result<(), StreamError> {
    assert!(matches!(
        ChainStream::<u8>::from_snapshot(
            SourceKind::Ipc,
            Some(RetainedStart {
                kind: SourceKind::Ipc,
                block: NEXT,
                sequence: 20
            }),
            SNAPSHOT,
            BTreeSet::new(),
            BTreeSet::new(),
            4,
        ),
        Err(StreamError::SnapshotUnavailable)
    ));
    let mut fixture = Fixture::active(4)?;
    let _update = fixture.send(end(NEXT, 0))?;
    let fork = BlockId {
        number: 12,
        hash: [99; 32],
    };
    assert!(matches!(
        fixture.send(start(fork, SNAPSHOT.hash)),
        Err(StreamError::BlockLifecycle)
    ));
    assert!(!fixture.stream.is_ready());
    Ok(())
}
