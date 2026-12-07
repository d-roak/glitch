#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_data::solana::{Concentration, SafetyFeatures, token_safety};
use serde_json::{Value, json};

const VAULT: &str = "4vJ9JU1bJJE96FWSJKvHsmmFADCg4gpZQff4P3bkLKi";

fn fixture(source: &str) -> [Value; 3] {
    serde_json::from_str(source).unwrap()
}

fn parse(bundle: &[Value; 3], max_slot_span: u64) -> Option<SafetyFeatures> {
    let [mint, supply, largest] = bundle.each_ref().map(Value::to_string);
    token_safety(
        VAULT,
        mint.as_bytes(),
        supply.as_bytes(),
        largest.as_bytes(),
        max_slot_span,
    )
    .ok()
}

#[test]
fn revoked_authorities_and_vault_exclusion_are_exact() {
    let bundle = fixture(include_str!("fixtures/solana/revoked.json"));
    let features = parse(&bundle, 2).unwrap();
    assert_eq!(features, parse(&bundle, 2).unwrap());
    assert!(!features.mint_authority_present);
    assert!(!features.freeze_authority_present);
    assert!(!features.transfer_fee_config);
    assert!(!features.transfer_hook);
    assert_eq!(features.decimals, 6);
    assert_eq!(features.first_slot, 501);
    assert_eq!(features.last_slot, 503);
    assert_eq!(
        features.top_one,
        Concentration {
            amount: 100,
            supply: 1_000
        }
    );
    assert_eq!(
        features.top_ten,
        Concentration {
            amount: 190,
            supply: 1_000
        }
    );
}

#[test]
fn restricted_mint_retains_adverse_features() {
    let bundle = fixture(include_str!("fixtures/solana/restricted.json"));
    let features = parse(&bundle, 2).unwrap();
    assert!(features.mint_authority_present);
    assert!(features.freeze_authority_present);
    assert!(features.transfer_fee_config);
    assert!(features.transfer_hook);
    assert_eq!(features.top_one.amount, 500);
}

#[test]
fn missing_malformed_or_inconsistent_evidence_rejects() {
    let bundle = fixture(include_str!("fixtures/solana/revoked.json"));
    assert!(parse(&bundle, 1).is_none());
    for (response, pointer, replacement) in [
        (0, "/result/value", Value::Null),
        (0, "/result/value/owner", json!("unknown")),
        (0, "/result/value/data/0", json!("AAAA")),
        (1, "/id", json!(1)),
        (1, "/result/value/amount", json!("1001")),
        (2, "/result/value/1/decimals", json!(8)),
        (2, "/result/value/1/amount", json!("1001")),
        (2, "/result/value/1/address", json!(VAULT)),
        (2, "/result/value", json!([])),
    ] {
        let mut malformed = bundle.clone();
        *malformed[response].pointer_mut(pointer).unwrap() = replacement;
        assert!(parse(&malformed, 2).is_none(), "{pointer}");
    }
}

#[test]
fn unknown_duplicate_and_truncated_extensions_reject() {
    use base64::Engine;
    let codec = base64::prelude::BASE64_STANDARD;
    let bundle = fixture(include_str!("fixtures/solana/restricted.json"));
    let encoded = bundle[0]["result"]["value"]["data"][0].as_str().unwrap();
    let original = codec.decode(encoded).unwrap();
    for bytes in [
        [&original[..166], &[255, 0, 0, 0]].concat(),
        [&original[..], &original[166..278]].concat(),
        original[..original.len() - 1].to_vec(),
    ] {
        let mut malformed = bundle.clone();
        let account = &mut malformed[0]["result"]["value"];
        account["space"] = json!(bytes.len());
        account["data"][0] = json!(codec.encode(bytes));
        assert!(parse(&malformed, 2).is_none());
    }
}

#[test]
fn validates_full_width_pubkeys() {
    use glitch_data::solana::is_pubkey;
    assert!(is_pubkey(VAULT));
    assert!(is_pubkey("11111111111111111111111111111111"));
    assert!(!is_pubkey("111111111111111111111111111111111"));
    assert!(!is_pubkey("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"));
}
