use std::collections::BTreeSet;

use glitch_data::solana::is_pubkey;
use serde_json::Value;

use crate::{Error, wire::decode};

pub(super) const PROFILES: &str = "https://api.dexscreener.com/token-profiles/latest/v1";
pub(super) const TOKENS: &str = "https://api.dexscreener.com/tokens/v1/solana";
const MAX_MINTS: usize = 30;
const MAX_POOLS: usize = 3;
const MAX_AGE_MS: u64 = 86_400_000;

fn rows(bytes: &[u8]) -> Result<Vec<Value>, Error> {
    match decode(bytes)? {
        Value::Array(rows) => Ok(rows),
        _ => Err(Error::InvalidSolanaDiscovery),
    }
}

pub(super) fn profile_mints(bytes: &[u8]) -> Result<Vec<String>, Error> {
    let mut seen = BTreeSet::new();
    Ok(rows(bytes)?
        .iter()
        .filter(|row| row.get("chainId").and_then(Value::as_str) == Some("solana"))
        .filter_map(|row| row.get("tokenAddress").and_then(Value::as_str))
        .filter(|mint| is_pubkey(mint) && seen.insert((*mint).to_owned()))
        .take(MAX_MINTS)
        .map(str::to_owned)
        .collect())
}

pub(super) fn select_pairs(
    bytes: &[u8],
    mints: &[String],
    received_ms: u64,
) -> Result<Vec<String>, Error> {
    let mints: BTreeSet<&str> = mints.iter().map(String::as_str).collect();
    let mut candidates: Vec<_> = rows(bytes)?
        .iter()
        .filter_map(|row| {
            let pool = row.get("pairAddress")?.as_str()?;
            let created = row.get("pairCreatedAt")?.as_u64()?;
            let age = received_ms.checked_sub(created)?;
            let matches_mint = ["/baseToken/address", "/quoteToken/address"]
                .iter()
                .filter_map(|path| row.pointer(path).and_then(Value::as_str))
                .any(|mint| mints.contains(mint));
            (row.get("chainId")?.as_str()? == "solana"
                && is_pubkey(pool)
                && age <= MAX_AGE_MS
                && matches_mint)
                .then(|| (age, pool.to_owned()))
        })
        .collect();
    candidates.sort_unstable();
    let mut seen = BTreeSet::new();
    Ok(candidates
        .into_iter()
        .map(|(_, pool)| pool)
        .filter(|pool| seen.insert(pool.clone()))
        .take(MAX_POOLS)
        .collect())
}
