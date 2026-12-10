#![allow(clippy::unwrap_used)]

use glitch_chain::{ChainCatalog, ProfileError};

const SLOT: &str = include_str!("fixtures/slot.toml");
const PAGE: &str = include_str!("fixtures/page.toml");

#[test]
fn access_list_savings_from_two_schedules() {
    let catalog = ChainCatalog::from_toml([SLOT, PAGE]).unwrap();
    let slot = &catalog.at(900001, 100).unwrap().rules().gas_schedule;
    let page = &catalog.at(900002, 100).unwrap().rules().gas_schedule;
    assert_eq!(
        (
            slot.access_list_saving_account(),
            slot.access_list_saving_key()
        ),
        (200, 200)
    );
    assert_eq!(
        (
            page.access_list_saving_account(),
            page.access_list_saving_key()
        ),
        (6500, -1000)
    );
}

#[test]
fn rejects_uncovered_blocks_and_chains() {
    let later = SLOT
        .split_once("[[profiles]]")
        .unwrap()
        .1
        .replace("valid_from_block = 100", "valid_from_block = 210")
        .replace("= 199\n", "= 299\n");
    let catalog =
        ChainCatalog::from_toml([format!("{SLOT}\n[[profiles]]{later}").as_str()]).unwrap();
    assert!(matches!(
        catalog.at(900002, 100),
        Err(ProfileError::UnknownChain { .. })
    ));
    for block in [99, 200, 209, 300] {
        assert!(matches!(
            catalog.at(900001, block),
            Err(ProfileError::UncoveredBlock { .. })
        ));
    }
    for (block, start) in [(100, 100), (199, 100), (210, 210), (299, 210)] {
        assert_eq!(
            catalog.at(900001, block).unwrap().rules().valid_from_block,
            start
        );
    }
    let old = ChainCatalog::from_toml([SLOT]).unwrap();
    assert_eq!(
        old.at(900001, 199).unwrap().hash(),
        catalog.at(900001, 199).unwrap().hash()
    );
    assert_ne!(
        catalog.at(900001, 199).unwrap().hash(),
        catalog.at(900001, 210).unwrap().hash()
    );
}

#[test]
fn rejects_duplicate_chains_and_overlapping_windows() {
    assert!(matches!(
        ChainCatalog::from_toml([SLOT, SLOT]),
        Err(ProfileError::DuplicateChain { .. })
    ));
    let window = SLOT.split_once("[[profiles]]").unwrap().1;
    for start in [100, 199] {
        let overlapping = window.replace(
            "valid_from_block = 100",
            &format!("valid_from_block = {start}"),
        );
        let doc = format!("{SLOT}\n[[profiles]]{overlapping}");
        assert!(
            matches!(ChainCatalog::from_toml([doc.as_str()]), Err(ProfileError::Overlap { block, .. }) if block == start)
        );
    }
}

#[test]
fn rejects_invalid_profiles() {
    for (fixture, from, to, expected) in [
        (
            PAGE,
            "kind = \"limit\"",
            "kind = \"limit\", refunds = \"enabled\"",
            "unknown field",
        ),
        (PAGE, "slots = 64", "slots = 1", "power of two"),
        (PAGE, "slots = 64", "slots = 63", "power of two"),
        (
            SLOT,
            "[{ kind = \"priority_fee\" }]",
            "[]",
            "ordering must not be empty",
        ),
        (
            SLOT,
            "{ kind = \"priority_fee\" }",
            "{ kind = \"onchain_auction\", handler = \"0x0000000000000000000000000000000000000000\", section = \"before_public\" }",
            "non-zero",
        ),
        (
            SLOT,
            "max_depth = 2",
            "max_depth = 0",
            "finality within one block",
        ),
        (SLOT, "[0, 1, 2, 4]", "[0, 256]", "[0, 1, 2, 3, 4]"),
        (
            SLOT,
            "valid_through_block = 199",
            "valid_through_block = 99",
            "reversed block",
        ),
        (
            SLOT,
            "warm_access = 100",
            "warm_access = 100\nunrecognized = 1",
            "unknown field",
        ),
        (
            SLOT,
            "chain_id = 900001",
            "chain_id = 900001\nunrecognized = 1",
            "unknown field",
        ),
        (
            SLOT,
            "gas_schedule = [{ url = \"https://example.net/synthetic/gas_schedule\", retrieved_at = \"2024-02-29\" }]",
            "gas_schedule = []",
            "missing citation for GasSchedule",
        ),
        (
            SLOT,
            "https://example.net/synthetic/identity",
            "https:///synthetic/identity",
            "invalid HTTPS citation",
        ),
        (
            SLOT,
            "2024-02-29",
            "2023-02-29",
            "invalid HTTPS citation or retrieval date",
        ),
        (
            PAGE,
            "10000000000000000000",
            "340282366920938463463374607431768211456",
            "wei exceeds u128",
        ),
    ] {
        assert!(fixture.contains(from));
        let doc = fixture.replace(from, to);
        let failure = ChainCatalog::from_toml([doc.as_str()])
            .unwrap_err()
            .to_string();
        assert!(failure.contains(expected), "{failure}");
    }
}

#[test]
fn hash_binds_identity_and_semantics_with_a_stable_wire_format() {
    fn hash(document: &str) -> String {
        ChainCatalog::from_toml([document])
            .unwrap()
            .at(900001, 100)
            .unwrap()
            .hash()
            .as_str()
            .to_owned()
    }
    let original = hash(SLOT);
    let reordered = SLOT
        .replace("[0, 1, 2, 4]", "[4, 1, 0, 2]")
        .replace("warm_access = 100", "warm_access=100 # comment");
    assert_eq!(hash(&reordered), original);
    assert_ne!(
        hash(&SLOT.replace("warm_access = 100", "warm_access = 101")),
        original
    );
    assert_ne!(hash(&SLOT.replace("2024-02-29", "2024-03-01")), original);
    let other_chain = ChainCatalog::from_toml([SLOT.replace("900001", "900003").as_str()]).unwrap();
    assert_ne!(
        other_chain.at(900003, 100).unwrap().hash().as_str(),
        original
    );
    assert_eq!(
        original,
        "2e60c2446e6c46d85478f21fa99793358e9609cfd46e39d26099bd3b06140bbe"
    );
}
