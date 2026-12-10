use super::*;

const fn id(value: u8) -> Word {
    [value; 32]
}

fn fixture() -> ForkState<u64> {
    ForkState::new(
        id(0),
        BlockId {
            number: 10,
            hash: id(100),
        },
        100,
        2,
        32,
    )
}

fn stage(state: &mut ForkState<u64>, child: u8, parent: u8, height: u64) -> Result<(), ForkError> {
    state.propose(id(child), id(parent), height, id(parent + 100))
}

fn end(state: &mut ForkState<u64>, child: u8) -> Result<(), ForkError> {
    state.complete(id(child), id(child + 100), |value| value + u64::from(child))
}

#[test]
fn sibling_is_staged_without_applying_and_finalization_prunes_its_descendants()
-> Result<(), ForkError> {
    let mut state = fixture();
    stage(&mut state, 1, 0, 11)?;
    stage(&mut state, 2, 0, 11)?;
    end(&mut state, 1)?;
    end(&mut state, 2)?;
    stage(&mut state, 3, 2, 12)?;
    end(&mut state, 3)?;
    assert_eq!(state.state(), Some((id(1), &101)));
    assert_eq!(state.check_basis(id(2)), Err(ForkError::InactiveBasis));
    state.finalize(id(1))?;
    assert_eq!(state.finalized().hash, id(101));
    assert_eq!(state.check_basis(id(0)), Err(ForkError::InactiveBasis));
    assert_eq!(
        state.select(id(3), |_| Some(200)),
        Err(ForkError::UnknownProposal)
    );
    assert_eq!(state.check_basis(id(1)), Err(ForkError::GateClosed));
    Ok(())
}

#[test]
fn sibling_wins_at_two_deep_and_invalidates_the_old_basis() -> Result<(), ForkError> {
    let mut state = fixture();
    for (child, parent, height) in [(1, 0, 11), (2, 1, 12), (3, 0, 11)] {
        stage(&mut state, child, parent, height)?;
        end(&mut state, child)?;
    }
    assert_eq!(state.check_basis(id(2)), Ok(()));
    assert_eq!(
        state.select(id(3), |_| None),
        Err(ForkError::RecoveryFailed)
    );
    assert_eq!(state.state(), None);
    assert_eq!(state.check_basis(id(2)), Err(ForkError::GateClosed));
    state.select(id(3), |pin| {
        assert_eq!(
            pin,
            BlockId {
                number: 11,
                hash: id(103)
            }
        );
        Some(203)
    })?;
    assert_eq!(state.state(), Some((id(3), &203)));
    assert_eq!(state.check_basis(id(2)), Err(ForkError::InactiveBasis));
    assert_eq!(state.check_basis(id(3)), Ok(()));
    Ok(())
}

#[test]
fn three_deep_is_sticky_and_never_invokes_recovery() -> Result<(), ForkError> {
    let mut state = fixture();
    for (child, parent, height) in [(1, 0, 11), (2, 1, 12), (3, 2, 13), (4, 0, 11)] {
        stage(&mut state, child, parent, height)?;
        end(&mut state, child)?;
    }
    let mut recovery_calls = 0;
    assert_eq!(
        state.select(id(4), |_| {
            recovery_calls += 1;
            Some(204)
        }),
        Err(ForkError::ReorgTooDeep)
    );
    assert_eq!(recovery_calls, 0);
    assert_eq!(
        state.select(id(3), |_| Some(103)),
        Err(ForkError::ReorgTooDeep)
    );
    assert_eq!(state.check_basis(id(3)), Err(ForkError::GateClosed));
    Ok(())
}

#[test]
fn bad_parent_hash_closes_gate_and_incomplete_selection_cannot_reopen() -> Result<(), ForkError> {
    let mut state = fixture();
    stage(&mut state, 1, 0, 11)?;
    assert_eq!(
        state.propose(id(2), id(0), 11, id(99)),
        Err(ForkError::ParentBreak)
    );
    assert_eq!(
        state.select(id(1), |_| Some(101)),
        Err(ForkError::IncompleteProposal)
    );
    end(&mut state, 1)?;
    assert_eq!(state.check_basis(id(1)), Err(ForkError::GateClosed));
    state.select(id(1), |_| Some(101))?;
    assert_eq!(state.check_basis(id(1)), Ok(()));
    Ok(())
}

#[test]
fn inactive_finalization_waits_for_recovery_and_abandons_old_branch() -> Result<(), ForkError> {
    let mut state = fixture();
    for child in [1, 2] {
        stage(&mut state, child, 0, 11)?;
        end(&mut state, child)?;
    }
    assert_eq!(
        state.finalize(id(2)),
        Err(ForkError::FinalizationNeedsRecovery)
    );
    assert_eq!(state.finalized().hash, id(100));
    assert_eq!(state.check_basis(id(1)), Err(ForkError::GateClosed));
    state.select(id(2), |_| Some(102))?;
    state.finalize(id(2))?;
    assert_eq!(state.finalized().hash, id(102));
    assert_eq!(state.check_basis(id(2)), Ok(()));
    assert_eq!(state.check_basis(id(1)), Err(ForkError::InactiveBasis));
    Ok(())
}
