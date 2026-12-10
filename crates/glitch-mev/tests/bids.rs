#![allow(clippy::expect_used)]

use glitch_chain::ChainCatalog;
use glitch_mev::bid::*;
use proptest::prelude::*;

fn probability(ppm: u32) -> Probability {
    Probability::new(ppm).expect("valid test probability")
}

fn candidate() -> Candidate {
    Candidate {
        profit: 1_000_000,
        gas_limit: 100,
        base_fee: 10,
    }
}

proptest! {
    #[test]
    fn limit_billed_ev_strictly_decreases_with_gas_limit(
        limit in 1u64..100_000, extra in 1u64..100_000, tip in 1u64..100, ppm in 0u32..=1_000_000,
    ) {
        let terms = PriorityTerms::Limit;
        let mut candidate = Candidate { gas_limit: limit, ..candidate() };
        let lower = PriorityFee::value(&candidate, &terms, u128::from(tip), probability(ppm))?;
        candidate.gas_limit += extra;
        let higher = PriorityFee::value(&candidate, &terms, u128::from(tip), probability(ppm))?;
        prop_assert!(lower.ev_numerator() > higher.ev_numerator());
    }
}

#[test]
fn values_use_mechanism_specific_losing_costs() -> Result<(), BidError> {
    let candidate = candidate();
    let half = probability(500_000);
    let used = PriorityFee::value(
        &candidate,
        &PriorityTerms::Used {
            win: 80,
            revert: 20,
        },
        2,
        half,
    )?;
    assert_eq!(used.ev_numerator() / 1_000_000_000_000u128, 499_400.into());
    let bundle = BuilderBundle::value(&candidate, &BundleTerms { used: 80 }, 100_000, half)?;
    assert_eq!(
        bundle.ev_numerator() / 1_000_000_000_000u128,
        449_600.into()
    );
    let terms = AuctionTerms {
        section: half,
        late: half,
        unsorted_success: half,
        floor_tip: 2,
        pay_on_fail: false,
        min_out: 1,
        callback_min_profit: 0,
    };
    let auction = OnchainAuction::value(&candidate, &terms, 100_000, half)?;
    assert_eq!(
        auction.ev_numerator() / 1_000_000_000_000u128,
        199_000.into()
    );
    assert_eq!(
        OnchainAuction::value(
            &candidate,
            &AuctionTerms {
                pay_on_fail: true,
                ..terms
            },
            100_000,
            half
        ),
        Err(BidError::UnsafeAuction)
    );
    Ok(())
}

#[test]
fn priority_cap_is_on_total_wei_and_shadow_keeps_no_bid() -> Result<(), Box<dyn std::error::Error>>
{
    let catalog =
        ChainCatalog::from_toml([include_str!("../../glitch-chain/tests/fixtures/page.toml")])?;
    let profile = catalog.at(900_002, 100)?;
    let table = ObservationSet::<PriorityFee>::default();
    let key = BlockKey {
        chain: 900_002,
        actor: [1; 32],
        block: 100,
    };
    let config = BidConfig::new(probability(10_000), 0, 0)?;
    let fit = FitConfig::new(probability(500_000), 2)?;
    let request = Request {
        key,
        profile,
        candidate: candidate(),
        terms: PriorityTerms::Limit,
    };
    let mut shadow = table.evaluate(&request, &fit, &config, &[101]);
    assert_eq!(shadow.decision, Ok(None));
    shadow.winning_bid = Some(120);
    assert_eq!(shadow.winning_bid, Some(120));
    let bid = table
        .evaluate(&request, &fit, &config, &[100])
        .decision?
        .ok_or("missing bid")?;
    assert_eq!(bid.amount, 100);
    assert_eq!(bid.total_bid_wei, 10_000);
    Ok(())
}

#[test]
fn fit_pools_reversed_bids_and_excludes_other_cohorts_and_target_block()
-> Result<(), Box<dyn std::error::Error>> {
    let catalog = ChainCatalog::from_toml([
        include_str!("../../glitch-chain/tests/fixtures/page.toml"),
        include_str!("../../glitch-chain/tests/fixtures/slot.toml"),
    ])?;
    let profile = catalog.at(900_002, 100)?;
    let other_profile = catalog.at(900_001, 100)?;
    let target = BlockKey {
        chain: 900_002,
        actor: [1; 32],
        block: 150,
    };
    let config = BidConfig::new(probability(10_000), 0, 0)?;
    let fit = FitConfig::new(probability(250_000), 1)?;
    let mut table = ObservationSet::<PriorityFee>::default();
    for (key, profile, bid, won) in [
        (
            BlockKey {
                block: 100,
                ..target
            },
            profile,
            10,
            true,
        ),
        (
            BlockKey {
                block: 101,
                ..target
            },
            profile,
            20,
            false,
        ),
        (
            BlockKey {
                block: 102,
                ..target
            },
            profile,
            30,
            true,
        ),
        (
            BlockKey {
                block: 103,
                actor: [2; 32],
                ..target
            },
            profile,
            30,
            false,
        ),
        (
            BlockKey {
                block: 104,
                ..target
            },
            other_profile,
            30,
            false,
        ),
        (
            BlockKey {
                block: 104,
                chain: 900_003,
                ..target
            },
            profile,
            30,
            false,
        ),
        (target, profile, 30, false),
        (
            BlockKey {
                block: 151,
                ..target
            },
            profile,
            30,
            false,
        ),
    ] {
        let request = Request {
            key,
            profile,
            candidate: candidate(),
            terms: PriorityTerms::Limit,
        };
        let mut row = table.evaluate(&request, &fit, &config, &[]);
        row.winning_bid = Some(bid);
        row.outcome = Some(Outcome {
            our_bid: bid,
            won,
            placement: None,
            billed_gas: Some(100),
        });
        table.record(row);
    }
    let curve = table.fit(target, profile.hash(), &fit);
    for (bid, ppm) in [
        (0, 250_000),
        (10, 375_000),
        (19, 375_000),
        (20, 375_000),
        (30, 625_000),
        (100, 625_000),
    ] {
        assert_eq!(curve.probability(bid).ppm(), ppm);
    }
    let request = Request {
        key: BlockKey {
            block: 149,
            ..target
        },
        profile,
        candidate: candidate(),
        terms: PriorityTerms::Limit,
    };
    assert_eq!(
        choose_bid(&request, &curve, &config, &[10]),
        Err(BidError::InvalidCandidate)
    );
    assert_eq!(
        table.rows(target).first().and_then(|row| row.winning_bid),
        Some(30)
    );
    Ok(())
}

#[test]
fn auction_quotes_only_the_expected_block_at_the_floor_tip()
-> Result<(), Box<dyn std::error::Error>> {
    let document = include_str!("../../glitch-chain/tests/fixtures/page.toml").replace(
        r#"{ kind = "priority_fee" }"#,
        r#"{ kind = "onchain_auction", handler = "0x0000000000000000000000000000000000000001", section = "before_public" }"#,
    );
    let catalog = ChainCatalog::from_toml([document.as_str()])?;
    let key = BlockKey {
        chain: 900_002,
        actor: [1; 32],
        block: 100,
    };
    let mut request = Request {
        key,
        profile: catalog.at(key.chain, key.block)?,
        candidate: candidate(),
        terms: AuctionTerms {
            section: probability(800_000),
            late: probability(200_000),
            unsorted_success: probability(500_000),
            floor_tip: 2,
            pay_on_fail: false,
            min_out: 50,
            callback_min_profit: 100,
        },
    };
    let table = ObservationSet::<OnchainAuction>::default();
    let config = BidConfig::new(probability(100_000), 0, 100)?;
    let fit = FitConfig::new(probability(500_000), 2)?;
    let decision = table
        .evaluate(&request, &fit, &config, &[100, 101])
        .decision?;
    let bid = decision.ok_or("missing bid")?;
    assert_eq!(bid.amount, 100);
    assert_eq!(bid.inclusion_tip, Some(2));
    assert_eq!(bid.target_block, 100);
    assert_eq!(bid.mechanism(), MechanismId::OnchainAuction);
    request.terms.callback_min_profit = 99;
    assert_eq!(
        table.evaluate(&request, &fit, &config, &[100]).decision,
        Err(BidError::UnsafeAuction)
    );
    request.terms.callback_min_profit = 100;
    request.terms.pay_on_fail = true;
    assert_eq!(
        table.evaluate(&request, &fit, &config, &[]).decision,
        Err(BidError::UnsafeAuction)
    );
    Ok(())
}

#[test]
fn ev_threshold_is_strict_and_profit_floor_is_inclusive() -> Result<(), Box<dyn std::error::Error>>
{
    let catalog =
        ChainCatalog::from_toml([include_str!("../../glitch-chain/tests/fixtures/page.toml")])?;
    let key = BlockKey {
        chain: 900_002,
        actor: [1; 32],
        block: 100,
    };
    let request = Request {
        key,
        profile: catalog.at(key.chain, key.block)?,
        candidate: candidate(),
        terms: PriorityTerms::Limit,
    };
    let table = ObservationSet::<PriorityFee>::default();
    let fit = FitConfig::new(probability(500_000), 2)?;
    // Base and tip cost 1,100 wei in both outcomes. The gross expected profit is 500,000.
    let at_ev_limit = BidConfig::new(probability(10_000), 498_900, 0)?;
    assert_eq!(
        table.evaluate(&request, &fit, &at_ev_limit, &[1]).decision,
        Ok(None)
    );
    let at_profit_floor = BidConfig::new(probability(10_000), 498_899, 998_900)?;
    assert!(
        table
            .evaluate(&request, &fit, &at_profit_floor, &[1])
            .decision?
            .is_some()
    );
    let below_profit_floor = BidConfig::new(probability(10_000), 498_899, 998_901)?;
    assert_eq!(
        table
            .evaluate(&request, &fit, &below_profit_floor, &[1])
            .decision,
        Ok(None)
    );
    Ok(())
}
