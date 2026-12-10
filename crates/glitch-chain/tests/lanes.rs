#![allow(clippy::unwrap_used)]

use glitch_chain::ChainCatalog;
use glitch_chain::lanes::*;

const CHAIN: u64 = 900001;
const START: Block = Block {
    number: 100,
    hash: [1; 32],
};
const AFTER: Block = Block {
    number: 102,
    hash: [2; 32],
};
const TAKER: LaneKind = LaneKind {
    role: Role::Taker,
    delegated: false,
};
const LIMITS: SpendLimits = SpendLimits {
    gas_limit: 10,
    max_fee: 10,
    eoa_bid: 5,
};
const INTENT: [u8; 32] = [3; 32];

fn catalog() -> ChainCatalog {
    let source = include_str!("fixtures/slot.toml").replace(
        "reserve = { kind = \"none\" }",
        "reserve = { kind = \"min_balance\", wei = \"20\", delegated_eoa = \"strict\" }\nreplacement = { min_bump_bps = 1000 }",
    );
    ChainCatalog::from_toml([source.as_str()]).unwrap()
}

fn book(balances: &[u128]) -> LaneBook {
    LaneBook::from_snapshot(
        CHAIN,
        START,
        balances
            .iter()
            .enumerate()
            .map(|(index, balance)| AccountSnapshot {
                block: START,
                kind: TAKER,
                address: [u8::try_from(index + 1).unwrap(); 20],
                nonce: 7,
                balance: *balance,
            }),
    )
    .unwrap()
}

#[test]
fn balance_floor_and_one_intent_per_account() {
    let catalog = catalog();
    let mut lanes = book(&[124, 125, 126]);
    let first = lanes
        .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
        .unwrap()
        .unwrap();
    let second = lanes
        .acquire(&catalog, TAKER, 101, LIMITS, [4; 32])
        .unwrap()
        .unwrap();
    assert_eq!(first.address(), [2; 20]);
    assert_eq!(second.address(), [3; 20]);
    assert!(
        lanes
            .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
            .unwrap()
            .is_none()
    );
}

#[test]
fn unknown_stays_locked_until_absence_and_expiry_are_proven() {
    let catalog = catalog();
    let mut lanes = book(&[125]);
    let attempt = lanes
        .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
        .unwrap()
        .unwrap();
    lanes.mark_unknown(&attempt).unwrap();
    assert!(
        lanes
            .acquire(&catalog, TAKER, 102, LIMITS, INTENT)
            .unwrap()
            .is_none()
    );
    for (block, observation) in [
        (
            Block {
                number: 101,
                hash: [2; 32],
            },
            Observation::Absent,
        ),
        (AFTER, Observation::Seen),
    ] {
        assert_eq!(
            lanes.reconcile(&attempt, block, 7, 125, observation),
            Ok(State::Unknown)
        );
    }
    assert_eq!(
        lanes.reconcile(
            &attempt,
            Block {
                number: 103,
                hash: [3; 32]
            },
            7,
            125,
            Observation::Absent
        ),
        Ok(State::Ready)
    );
    let next = lanes
        .acquire(&catalog, TAKER, 104, LIMITS, [4; 32])
        .unwrap()
        .unwrap();
    assert_eq!(next.nonce(), 7);
    assert_eq!(lanes.mark_unknown(&attempt), Err(Reject::StaleAssignment));
}

#[test]
fn completion_updates_balance_and_foreign_consumption_quarantines() {
    let catalog = catalog();
    let mut lanes = book(&[125, 125]);
    let own = lanes
        .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
        .unwrap()
        .unwrap();
    let foreign = lanes
        .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
        .unwrap()
        .unwrap();
    assert_eq!(
        lanes.reconcile(&own, AFTER, 8, 124, Observation::Landed),
        Ok(State::Ready)
    );
    assert_eq!(
        lanes.reconcile(&foreign, AFTER, 8, 130, Observation::Foreign),
        Ok(State::Quarantined)
    );
    assert!(
        lanes
            .acquire(&catalog, TAKER, 103, LIMITS, INTENT)
            .unwrap()
            .is_none()
    );
}

#[test]
fn replacement_is_same_intent_and_preserves_tip_and_fee_bump() {
    let catalog = catalog();
    let mut lanes = book(&[1035, 1035]);
    let limits = SpendLimits {
        max_fee: 101,
        ..LIMITS
    };
    let original = lanes
        .acquire(&catalog, TAKER, 101, limits, INTENT)
        .unwrap()
        .unwrap();
    let other = lanes
        .acquire(&catalog, TAKER, 101, limits, [4; 32])
        .unwrap()
        .unwrap();
    let profile = catalog.at(CHAIN, 101).unwrap();
    let old = Fees {
        max_fee: 91,
        tip: 10,
    };
    let check = |assignment, max_fee, tip| {
        can_replace(profile, &original, old, assignment, Fees { max_fee, tip })
    };
    assert_eq!(check(&other, 100, 10), Err(Reject::DifferentIntent));
    assert_eq!(check(&original, 100, 9), Err(Reject::TipLowered));
    assert_eq!(check(&original, 100, 10), Err(Reject::FeeBumpTooSmall));
    assert_eq!(check(&original, 101, 10), Ok(()));
    assert_eq!(check(&original, 101, 102), Err(Reject::InvalidFee));
}

#[test]
fn rejects_stale_observations_and_assignments_from_another_book() {
    let catalog = catalog();
    let mut lanes = book(&[125]);
    let mut other = book(&[125]);
    let attempt = lanes
        .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
        .unwrap()
        .unwrap();
    let foreign = other
        .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
        .unwrap()
        .unwrap();
    assert_eq!(lanes.mark_unknown(&foreign), Err(Reject::StaleAssignment));
    lanes.mark_unknown(&attempt).unwrap();
    let later = Block {
        number: 103,
        hash: [3; 32],
    };
    assert_eq!(
        lanes.reconcile(&attempt, later, 7, 125, Observation::Seen),
        Ok(State::Unknown)
    );
    assert_eq!(
        lanes.reconcile(&attempt, AFTER, 7, 125, Observation::Absent),
        Err(Reject::InvalidEvidence)
    );
    assert!(
        lanes
            .acquire(&catalog, TAKER, 104, LIMITS, INTENT)
            .unwrap()
            .is_none()
    );
}

#[test]
fn separates_delegated_accounts_and_requires_an_explicit_bump_policy() {
    let catalog = ChainCatalog::from_toml([include_str!("fixtures/slot.toml")]).unwrap();
    let mut lanes = book(&[125]);
    let delegated = LaneKind {
        delegated: true,
        ..TAKER
    };
    assert!(
        lanes
            .acquire(&catalog, delegated, 101, LIMITS, INTENT)
            .unwrap()
            .is_none()
    );
    let attempt = lanes
        .acquire(&catalog, TAKER, 101, LIMITS, INTENT)
        .unwrap()
        .unwrap();
    let fees = Fees {
        max_fee: 10,
        tip: 1,
    };
    assert_eq!(
        can_replace(
            catalog.at(CHAIN, 101).unwrap(),
            &attempt,
            fees,
            &attempt,
            fees
        ),
        Err(Reject::MissingReplacementPolicy)
    );
}
