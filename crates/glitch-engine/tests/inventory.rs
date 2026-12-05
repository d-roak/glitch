#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use glitch_engine::inventory::{
    Direction, Exclusion, Fill, Funding, Reason, Side, TimestampGroup, reconstruct,
};
use glitch_num::Dec;

fn fill(time_ms: u64, tid: u64, start: &str, side: Side, direction: Direction) -> Fill<'static> {
    Fill {
        coin: "BTC",
        time_ms,
        tid,
        oid: 0,
        start: Dec::parse(start).unwrap(),
        size: Dec::parse("1").unwrap(),
        side,
        direction,
        closed_pnl: Dec::parse("0").unwrap(),
        fee: Dec::parse("-0.125").unwrap(),
        builder_fee: Dec::parse("0").unwrap(),
        fee_token: "USDC",
    }
}

#[test]
fn signed_cash_components_and_coverage_are_separate() {
    let open = fill(10, 1, "0", Side::Buy, Direction::OpenLong);
    let mut close = fill(30, 2, "1", Side::Sell, Direction::CloseLong);
    close.closed_pnl = Dec::parse("-2").unwrap();
    let funding = Funding {
        coin: "BTC",
        time_ms: 20,
        position: Dec::parse("1").unwrap(),
        usdc: Dec::parse("0.5").unwrap(),
    };

    let result = reconstruct(0..=30, &[close, open], &[funding]).unwrap();
    assert_eq!(result.fill_extent, Some(10..=30));
    assert_eq!(result.funding_extent, Some(20..=20));
    let btc = &result.coins["BTC"];
    let [episode] = btc.episodes.as_slice() else {
        panic!("expected one episode");
    };
    assert!(episode.reasons.is_empty());
    assert_eq!(
        episode
            .cash
            .reported_fee_net()
            .unwrap()
            .to_canonical_string(),
        "-1.250"
    );
    assert!(!result.live_eligible());
}

#[test]
fn same_timestamp_ids_are_groups_and_gaps_are_flagged() {
    let open = fill(10, 2, "0", Side::Buy, Direction::OpenLong);
    let add = fill(10, 1, "1", Side::Buy, Direction::OpenLong);

    let result = reconstruct(0..=30, &[open, add], &[]).unwrap();
    let reordered = reconstruct(0..=30, &[add, open], &[]).unwrap();
    assert_eq!(format!("{result:?}"), format!("{reordered:?}"));
    let btc = &result.coins["BTC"];
    assert_eq!(
        btc.same_timestamp_groups,
        vec![TimestampGroup {
            time_ms: 10,
            ids: vec![(1, 0), (2, 0)]
        }]
    );
    assert!(btc.gaps.iter().all(|gap| gap.possible_ordering_artifact));
    assert_eq!(btc.gaps.len(), 1);
    assert!(
        btc.episodes
            .iter()
            .all(|episode| episode.reasons.contains(&Reason::SameTimestampOrder))
    );
}

#[test]
fn spot_dust_is_excluded_and_native_dust_is_rejected() {
    let mut dust = fill(10, 1, "0", Side::Buy, Direction::SpotDustConversion);
    assert!(reconstruct(0..=30, &[dust], &[]).is_err());
    dust.coin = "@1";
    let result = reconstruct(0..=30, &[dust], &[]).unwrap();
    assert!(result.coins.is_empty());
    assert_eq!(result.excluded_fills[0].1, Exclusion::Spot);
    assert_eq!(result.fill_extent, Some(10..=10));
}

#[test]
fn rejects_duplicate_and_invalid_native_transitions() {
    let good = fill(10, 1, "0", Side::Buy, Direction::OpenLong);
    assert!(reconstruct(0..=30, &[good, good], &[]).is_err());
    let bad = fill(10, 1, "0", Side::Buy, Direction::CloseLong);
    assert!(reconstruct(0..=30, &[bad], &[]).is_err());
    assert!(reconstruct(11..=30, &[good], &[]).is_err());
}

#[test]
fn unsupported_same_coin_activity_and_funding_uncertainty_exclude_an_episode() {
    let open = fill(10, 1, "0", Side::Buy, Direction::OpenLong);
    let close = fill(30, 2, "1", Side::Sell, Direction::CloseLong);
    let mut excluded = fill(20, 3, "10", Side::Buy, Direction::OpenLong);
    excluded.fee_token = "HYPE";
    let event = Funding {
        coin: "BTC",
        time_ms: 20,
        position: Dec::parse("2").unwrap(),
        usdc: Dec::parse("0.5").unwrap(),
    };
    let result = reconstruct(
        0..=30,
        &[open, close, excluded],
        &[
            event,
            Funding {
                time_ms: 30,
                ..event
            },
        ],
    )
    .unwrap();
    let btc = &result.coins["BTC"];
    let [episode] = btc.episodes.as_slice() else {
        panic!("expected one episode");
    };
    assert_eq!(result.excluded_fills[0].1, Exclusion::NonUsdcFee);
    assert!(episode.reasons.contains(&Reason::UnsupportedFill));
    assert!(episode.reasons.contains(&Reason::FundingPositionMismatch));
    assert!(episode.reasons.contains(&Reason::FundingFillTimestampOrder));
    assert_eq!(episode.cash.funding.to_canonical_string(), "0.5");
    assert_eq!(btc.cash.funding.to_canonical_string(), "1.0");
}

#[test]
fn builder_fee_is_retained_under_both_interpretations() {
    let mut open = fill(10, 1, "0", Side::Buy, Direction::OpenLong);
    open.builder_fee = Dec::parse("0.25").unwrap();
    let close = fill(30, 2, "1", Side::Sell, Direction::CloseLong);
    let result = reconstruct(0..=30, &[open, close], &[]).unwrap();
    let episode = &result.coins["BTC"].episodes[0];
    assert_eq!(
        episode.reasons,
        [Reason::BuilderFeeInclusionUnknown].into_iter().collect()
    );
    assert_eq!(
        episode
            .cash
            .reported_fee_net()
            .unwrap()
            .to_canonical_string(),
        "0.250"
    );
    assert_eq!(
        episode
            .cash
            .net_if_builder_fee_additional()
            .unwrap()
            .to_canonical_string(),
        "0.000"
    );
}

#[test]
fn funding_only_and_empty_histories_carry_no_fill_coverage() {
    let event = Funding {
        coin: "BTC",
        time_ms: 20,
        position: Dec::parse("2").unwrap(),
        usdc: Dec::parse("-0.5").unwrap(),
    };

    let result = reconstruct(0..=30, &[], &[event]).unwrap();
    assert_eq!(result.fill_extent, None);
    assert_eq!(result.funding_extent, Some(20..=20));
    assert!(result.coins["BTC"].episodes.is_empty());
    assert_eq!(
        result.coins["BTC"].cash.funding.to_canonical_string(),
        "-0.5"
    );
    assert!(reconstruct(0..=30, &[], &[event, event]).is_err());

    let empty = reconstruct(0..=30, &[], &[]).unwrap();
    assert!(empty.coins.is_empty());
    assert_eq!(empty.fill_extent, None);
    assert_eq!(empty.funding_extent, None);
}

#[test]
fn flat_anchor_after_a_gap_can_start_a_complete_episode() {
    let interrupted = fill(5, 1, "0", Side::Buy, Direction::OpenLong);
    let fresh = fill(10, 2, "0", Side::Sell, Direction::OpenShort);
    let close = fill(15, 3, "-1", Side::Buy, Direction::CloseShort);
    let result = reconstruct(0..=30, &[interrupted, fresh, close], &[]).unwrap();
    let btc = &result.coins["BTC"];
    assert_eq!(btc.gaps.len(), 1);
    assert!(!btc.gaps[0].possible_ordering_artifact);
    let [first, second] = btc.episodes.as_slice() else {
        panic!("expected two episodes");
    };
    assert_eq!(
        first.reasons,
        [Reason::RightCensored, Reason::SequenceGap]
            .into_iter()
            .collect()
    );
    assert!(second.reasons.is_empty());
}
