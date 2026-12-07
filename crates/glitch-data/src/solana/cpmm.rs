//! Offline replay of Raydium CPMM mainnet pool and LP mint state.

use super::{Account, Error, TOKEN, pubkey_bytes, read_mint, response};
use serde::Deserialize;
use serde_json::{Value, json};

const PROGRAM: &str = "CPMMoo8L3F4NbTegBCKVNunggL7H1ZpdTHKxQB5qKP1C";

#[derive(Debug, PartialEq, Eq)]
pub struct CpmmLpSupply {
    pub lp_mint: String,
    pub slot: u64,
    pub received_unix_ms: u64,
    pub decimals: u8,
    /// PoolState's denominator for pro-rata withdrawals, in raw LP units.
    pub pool_supply: u64,
    /// Outstanding SPL mint supply in raw LP units, including any escrow.
    pub minted_supply: u64,
    /// Supply difference, including any units never issued at initialization.
    pub unissued_or_burned: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    endpoint: String,
    started_unix_ms: u64,
    received_unix_ms: u64,
    request: Value,
    response: String,
}

/// Validate a trusted archive of one finalized base64 getMultipleAccounts
/// read, with the selected pool first and the expected LP mint second.
/// The research caller checks receipt time and slot against its decision
/// time and freshness bounds. This feature does not establish lock coverage.
pub fn cpmm_lp_supply(
    pool: &str,
    token: &str,
    archived_read: &[u8],
) -> Result<CpmmLpSupply, Error> {
    let archive: Archive = serde_json::from_slice(archived_read).map_err(Error::Json)?;
    let token = pubkey_bytes(token).ok_or(Error::Invalid("token address"))?;
    let lp_mint = archive
        .request
        .get("params")
        .and_then(|params| params.get(0))
        .and_then(|accounts| accounts.get(1))
        .and_then(Value::as_str)
        .ok_or(Error::Invalid("missing LP mint in request"))?;
    let lp_key = pubkey_bytes(lp_mint).ok_or(Error::Invalid("LP mint address"))?;
    if pubkey_bytes(pool).is_none()
        || pool == lp_mint
        || !archive.endpoint.starts_with("https://")
        || archive.started_unix_ms == 0
        || archive.started_unix_ms > archive.received_unix_ms
        || archive.request
            != json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "getMultipleAccounts",
                "params": [[pool, lp_mint], {"commitment": "finalized", "encoding": "base64"}]
            })
    {
        return Err(Error::Invalid("CPMM archive provenance or request"));
    }
    let (slot, [pool, mint]): (_, [Account; 2]) = response(archive.response.as_bytes(), 1)?;

    // Raydium PoolState layout, including the eight-byte Anchor discriminator.
    let bytes: [u8; 637] = pool
        .bytes()
        .and_then(|bytes| bytes.try_into().ok())
        .filter(|bytes: &[u8; 637]| bytes.starts_with(&[247, 237, 227, 245, 215, 195, 222, 70]))
        .filter(|_| pool.owner == PROGRAM)
        .ok_or(Error::Invalid("unsupported or malformed CPMM pool"))?;
    let [token_0, token_1] = [&bytes[168..200], &bytes[200..232]];
    if bytes[136..168] != lp_key
        || lp_key == [0; 32]
        || token_0 == token_1
        || token_0 == [0; 32]
        || token_1 == [0; 32]
        || token_0 == lp_key
        || token_1 == lp_key
        || (token_0 != token && token_1 != token)
    {
        return Err(Error::Invalid("CPMM pool token or LP mint mismatch"));
    }

    let pool_supply = u64::from_le_bytes(
        bytes[333..341]
            .try_into()
            .map_err(|_| Error::Invalid("missing CPMM pool supply"))?,
    );
    let mint = (mint.owner == TOKEN)
        .then(|| read_mint(mint))
        .flatten()
        .filter(|mint| mint.decimals == bytes[330] && !mint.freeze_authority_present)
        .ok_or(Error::Invalid("unsupported or malformed CPMM LP mint"))?;
    let unissued_or_burned = pool_supply
        .checked_sub(mint.supply)
        .filter(|_| pool_supply != 0)
        .ok_or(Error::Invalid("inconsistent CPMM LP supply"))?;
    Ok(CpmmLpSupply {
        lp_mint: lp_mint.to_owned(),
        slot,
        received_unix_ms: archive.received_unix_ms,
        decimals: mint.decimals,
        pool_supply,
        minted_supply: mint.supply,
        unissued_or_burned,
    })
}
