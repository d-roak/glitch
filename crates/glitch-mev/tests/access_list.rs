#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use glitch_chain::ChainCatalog;
use glitch_mev::{
    Reject,
    access_list::{GuaranteedTouches, plan},
};

const SLOT: &str = include_str!("../../glitch-chain/tests/fixtures/slot.toml");
const PAGE: &str = include_str!("../../glitch-chain/tests/fixtures/page.toml");

fn key(slot: u16) -> [u8; 32] {
    let mut key = [0xff; 32];
    key[30..].copy_from_slice(&slot.to_be_bytes());
    key
}

fn touches(cold_account: bool, slots: impl IntoIterator<Item = u16>) -> GuaranteedTouches {
    GuaranteedTouches {
        cold_account,
        cold_reads: slots.into_iter().map(key).collect(),
    }
}

#[test]
fn slot_savings_must_cover_the_address_overhead() {
    let catalog = ChainCatalog::from_toml([SLOT]).unwrap();
    let profile = catalog.at(900001, 100).unwrap();
    let evidence = BTreeMap::from([
        ([1; 20], touches(false, 0..12)),
        ([2; 20], touches(false, 0..13)),
        ([3; 20], touches(true, [1, 0, 1])),
        ([4; 20], touches(true, [])),
    ]);
    assert_eq!(
        plan(profile, &evidence).unwrap(),
        BTreeMap::from([
            ([2; 20], (0..13).map(key).collect()),
            ([3; 20], vec![key(0), key(1)]),
            ([4; 20], vec![]),
        ])
    );
}

#[test]
fn negative_key_savings_omit_keys_even_when_the_account_is_profitable() {
    let catalog = ChainCatalog::from_toml([PAGE]).unwrap();
    let profile = catalog.at(900002, 100).unwrap();
    let evidence = BTreeMap::from([([1; 20], touches(true, [0, 64]))]);
    assert_eq!(
        plan(profile, &evidence).unwrap(),
        BTreeMap::from([([1; 20], vec![])])
    );
}

#[test]
fn page_savings_use_one_observed_key_per_page() {
    let page = PAGE.replace("cold_storage = 1000", "cold_storage = 4000");
    let catalog = ChainCatalog::from_toml([page.as_str()]).unwrap();
    let profile = catalog.at(900002, 100).unwrap();
    let evidence = BTreeMap::from([
        ([1; 20], touches(false, [60, 63])),
        ([2; 20], touches(false, [60, 63, 64, 65, u16::MAX])),
    ]);
    assert_eq!(
        plan(profile, &evidence).unwrap(),
        BTreeMap::from([([2; 20], vec![key(60), key(64), key(u16::MAX)])])
    );
}

#[test]
fn rejects_profiles_without_type_two_support() {
    let slot = SLOT.replace("tx_types = [0, 1, 2, 4]", "tx_types = [0, 1, 4]");
    let catalog = ChainCatalog::from_toml([slot.as_str()]).unwrap();
    let profile = catalog.at(900001, 100).unwrap();
    let evidence = BTreeMap::from([([1; 20], touches(true, [0]))]);
    assert_eq!(plan(profile, &evidence), Err(Reject::UnsupportedEnvelope));
}
