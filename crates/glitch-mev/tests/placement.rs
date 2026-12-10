#![allow(clippy::expect_used)]

use std::num::NonZeroU64;

use glitch_chain::ChainCatalog;
use glitch_mev::{bid, placement::*};

const AUCTION: &str = r#"{ kind = "onchain_auction", handler = "0x0101010101010101010101010101010101010101", section = "before_public" }"#;
const PRIORITY: &str = r#"{ kind = "priority_fee" }"#;
const BUNDLE: &str = r#"{ kind = "builder_bundle", endpoints = ["https://example.net/builder"] }"#;

fn catalog(order: &str) -> ChainCatalog {
    let source =
        include_str!("../../glitch-chain/tests/fixtures/page.toml").replace(PRIORITY, order);
    ChainCatalog::from_toml([source.as_str()]).expect("valid fixture profile")
}

fn tx(id: u8, tip: u128, bid: Option<u128>) -> Transaction {
    Transaction {
        hash: [id; 32],
        sender: [id; 20],
        nonce: 0,
        contract: bid.map(|_| [1; 20]),
        system: false,
        tip,
        bid,
    }
}

fn block(height: u64, transactions: &[Transaction]) -> Block<'_> {
    Block {
        id: BlockId {
            chain: 900_002,
            height,
            hash: [1; 32],
            parent: [0; 32],
        },
        finalized: true,
        leader: [2; 32],
        listed_as_auction: false,
        transactions,
    }
}

fn attempt(id: u8) -> Attempt {
    Attempt {
        transaction: [id; 32],
        target: None,
        bundle: false,
        attributed_winner: None,
    }
}

#[test]
fn detects_nonce_constrained_prefix_and_late_call() -> Result<(), Error> {
    let low = tx(1, 2, Some(10));
    let high = Transaction {
        nonce: 1,
        sender: low.sender,
        ..tx(2, 2, Some(30))
    };
    let public = tx(3, 10, None);
    let late = tx(4, 8, Some(40));
    let system = Transaction {
        system: true,
        ..tx(5, 0, None)
    };
    let txs = [system, low, high, public, late];
    let input = block(100, &txs);
    let catalog = catalog(AUCTION);
    let evidence = FinalizedPlacement::new(&input, &catalog)?;
    let sorted = evidence.classify(&attempt(2), &[])?.placement;
    assert_eq!(
        sorted,
        Placement::Landed {
            index: 2,
            section: Section::AuctionSorted { rank: 1 },
            ahead: vec![low],
            backrun: None,
        }
    );
    assert_eq!(
        sorted.bid_placement(),
        Some(bid::Placement::Sorted { position: 2 })
    );
    assert_eq!(
        evidence.classify(&attempt(4), &[])?.placement,
        Placement::Landed {
            index: 4,
            section: Section::AfterAuction,
            ahead: vec![low, high, public],
            backrun: None,
        }
    );
    Ok(())
}

#[test]
fn rejects_coincidence_and_independent_bid_inversion() -> Result<(), Error> {
    let first = tx(1, 10, Some(30));
    let second = tx(2, 9, Some(10));
    let public = tx(3, 7, None);
    let later_public = Transaction { nonce: 1, ..public };
    let catalog = catalog(AUCTION);
    for txs in [
        // A later high tip from a sender already seen after the run is insufficient.
        [
            first,
            second,
            public,
            Transaction {
                hash: [4; 32],
                tip: 20,
                ..later_public
            },
        ],
        // A strong tip witness cannot excuse an avoidable bid inversion.
        [second, first, tx(3, 20, None), tx(4, 7, None)],
    ] {
        let input = block(100, &txs);
        let placement = FinalizedPlacement::new(&input, &catalog)?
            .classify(&attempt(1), &[])?
            .placement;
        assert!(matches!(
            placement,
            Placement::Landed {
                section: Section::PriorityOrdered,
                ..
            }
        ));
    }
    Ok(())
}

#[test]
fn reports_bundle_adjacency_distance_intervening_transactions_and_fcfs() -> Result<(), Error> {
    let target = tx(1, 10, None);
    let middle = tx(2, 20, None);
    let ours = tx(3, 10, None);
    let bundle = Attempt {
        target: Some(target.hash),
        bundle: true,
        ..attempt(3)
    };
    let bundle_catalog = catalog(BUNDLE);
    for (txs, distance, between) in [
        (vec![target, ours], 1, vec![]),
        (vec![target, middle, ours], 2, vec![middle]),
        (vec![ours, middle, target], -2, vec![middle]),
    ] {
        let input = block(100, &txs);
        let result = FinalizedPlacement::new(&input, &bundle_catalog)?.classify(&bundle, &[])?;
        let Placement::Landed {
            section, backrun, ..
        } = result.placement
        else {
            return Err(Error::UnknownOrdering);
        };
        assert_eq!(
            section,
            Section::Bundle {
                contiguous_with_target: distance == 1
            }
        );
        assert_eq!(backrun, Some(Backrun { distance, between }));
    }
    let txs = [target, middle, ours];
    let input = block(100, &txs);
    let fcfs = catalog(r#"{ kind = "fcfs" }"#);
    let report = FinalizedPlacement::new(&input, &fcfs)?.classify(&attempt(3), &[])?;
    assert_eq!(
        report.placement,
        Placement::Landed {
            index: 2,
            section: Section::Fcfs,
            ahead: vec![target, middle],
            backrun: None,
        }
    );
    Ok(())
}

#[test]
fn finality_sibling_and_attribution_are_checked() -> Result<(), Error> {
    let winner = tx(7, 42, None);
    let canonical = [winner];
    let losing = [tx(1, 5, None)];
    let input = block(100, &canonical);
    let mut sibling = block(100, &losing);
    sibling.id.hash = [8; 32];
    sibling.finalized = false;
    let catalog = catalog(PRIORITY);
    assert!(matches!(
        FinalizedPlacement::new(&sibling, &catalog),
        Err(Error::NotFinalized)
    ));
    let report = FinalizedPlacement::new(&input, &catalog)?;
    let result = report.classify(
        &Attempt {
            attributed_winner: Some(winner.hash),
            ..attempt(1)
        },
        &[sibling],
    )?;
    assert_eq!(
        result.placement,
        Placement::Reorged {
            seen_in: BlockId {
                hash: [8; 32],
                ..input.id
            }
        }
    );
    assert_eq!(result.missed_winner, Some(winner));
    assert_eq!(
        report.classify(&attempt(2), &[])?,
        Report {
            placement: Placement::NotIncluded {
                reason: MissingReason::Missing
            },
            missed_winner: None,
        }
    );
    let unrelated = Block {
        id: BlockId {
            parent: [3; 32],
            ..input.id
        },
        finalized: false,
        ..input
    };
    assert_eq!(
        report.classify(&attempt(2), &[unrelated]),
        Err(Error::InvalidSibling)
    );
    Ok(())
}

#[test]
fn bid_model_uses_the_rolling_observed_rate() -> Result<(), Error> {
    let catalog = catalog(&format!("{AUCTION}, {PRIORITY}"));
    let sorted = [tx(1, 1, Some(10)), tx(2, 10, None)];
    let actual = block(100, &sorted);
    let listed = Block {
        listed_as_auction: true,
        ..block(101, &[])
    };
    let mut history = LeaderHistory::new(NonZeroU64::new(2).expect("nonzero"));
    history.record(&FinalizedPlacement::new(&actual, &catalog)?)?;
    let listed = FinalizedPlacement::new(&listed, &catalog)?;
    history.record(&listed)?;
    assert_eq!(history.record(&listed), Err(Error::NonIncreasingHeight));
    let key = bid::BlockKey {
        chain: actual.id.chain,
        actor: actual.leader,
        block: 102,
    };
    assert_eq!(
        history.rate(key)?,
        LeaderRate {
            samples: 2,
            listed: 1,
            sorted: 1
        }
    );
    assert_eq!(
        history.rate(bid::BlockKey { block: 101, ..key }),
        Err(Error::NonIncreasingHeight)
    );
    let request = |height| bid::Request::<bid::OnchainAuction> {
        key: bid::BlockKey {
            block: height,
            ..key
        },
        profile: catalog.at(key.chain, height).expect("covered height"),
        candidate: bid::Candidate {
            profit: 1000,
            gas_limit: 100,
            base_fee: 1,
        },
        terms: bid::AuctionTerms {
            section: bid::Probability::new(800_000).expect("ppm"),
            late: bid::Probability::new(100_000).expect("ppm"),
            unsorted_success: bid::Probability::new(0).expect("ppm"),
            floor_tip: 1,
            pay_on_fail: false,
            min_out: 1,
            callback_min_profit: 1,
        },
    };
    assert_eq!(
        request(102)
            .with_observed_leader(&history)?
            .expect("sorted sample")
            .terms
            .section
            .ppm(),
        400_000
    );
    assert!(request(103).with_observed_leader(&history)?.is_none());
    let recovered = block(103, &sorted);
    history.record(&FinalizedPlacement::new(&recovered, &catalog)?)?;
    assert!(request(104).with_observed_leader(&history)?.is_some());
    Ok(())
}
