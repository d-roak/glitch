#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_data::solana::cpmm_lp_supply;
use serde_json::{Value, json};

const POOL: &str = "7JuwJuNU88gurFnyWeiyGKbFmExMWcmRZntn9imEzdny";
const MINT: &str = "Ff68JGeEiUEF859B2xEaPX82vuFeuwxqoxGNHTZPAuKR";
const TOKEN: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
const SLOT: u64 = 478_486_651;
const ARCHIVE: &str = include_str!("fixtures/solana/raydium-cpmm.json");

#[test]
fn archived_pool_binds_to_lp_mint_and_same_slot_supply() {
    let report = cpmm_lp_supply(POOL, TOKEN, ARCHIVE.as_bytes()).unwrap();
    assert_eq!(report.lp_mint, MINT);
    assert_eq!(report.slot, SLOT);
    assert_eq!(report.pool_supply, 39_091_590);
    assert_eq!(report.minted_supply, 39_091_290);
    assert_eq!(report.unissued_or_burned, 300);
}

#[test]
fn rejects_unrelated_pool_token_and_substituted_mint_request() {
    assert!(cpmm_lp_supply(MINT, TOKEN, ARCHIVE.as_bytes()).is_err());
    assert!(cpmm_lp_supply(POOL, MINT, ARCHIVE.as_bytes()).is_err());
    let mut archive: Value = serde_json::from_str(ARCHIVE).unwrap();
    archive["request"]["params"][0][1] = json!(TOKEN);
    assert!(cpmm_lp_supply(POOL, TOKEN, &serde_json::to_vec(&archive).unwrap()).is_err());
}

#[test]
fn rejects_nonfinalized_and_missing_or_wrong_program_accounts() {
    let archive: Value = serde_json::from_str(ARCHIVE).unwrap();
    let mut unfinalized = archive.clone();
    unfinalized["request"]["params"][1]["commitment"] = json!("processed");
    assert!(cpmm_lp_supply(POOL, TOKEN, &serde_json::to_vec(&unfinalized).unwrap()).is_err());

    let response: Value = serde_json::from_str(archive["response"].as_str().unwrap()).unwrap();
    let mut wrong_program = response.clone();
    wrong_program["result"]["value"][0]["owner"] = json!(TOKEN);
    let mut missing_mint = response.clone();
    missing_mint["result"]["value"][1] = Value::Null;
    let mut bad_layout = response;
    bad_layout["result"]["value"][0]["data"][0] = json!("AAAA");
    for invalid in [wrong_program, missing_mint, bad_layout] {
        let mut archive = archive.clone();
        archive["response"] = json!(invalid.to_string());
        assert!(cpmm_lp_supply(POOL, TOKEN, &serde_json::to_vec(&archive).unwrap()).is_err());
    }
}

#[test]
fn rejects_mint_supply_greater_than_pool_denominator() {
    use base64::Engine;
    use base64::prelude::BASE64_STANDARD;

    let mut archive: Value = serde_json::from_str(ARCHIVE).unwrap();
    let mut response: Value = serde_json::from_str(archive["response"].as_str().unwrap()).unwrap();
    let data = &mut response["result"]["value"][1]["data"][0];
    let mut mint = BASE64_STANDARD.decode(data.as_str().unwrap()).unwrap();
    mint[36..44].copy_from_slice(&39_091_591_u64.to_le_bytes());
    *data = json!(BASE64_STANDARD.encode(mint));
    archive["response"] = json!(response.to_string());
    assert!(cpmm_lp_supply(POOL, TOKEN, &serde_json::to_vec(&archive).unwrap()).is_err());
}
