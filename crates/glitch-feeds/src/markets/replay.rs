//! Operator-provided, block-pinned public reserve evidence. No RPC on startup or request.

use std::{ffi::OsStr, fs::File, io::Read, path::Path};

use rustix::fs::{Mode, OFlags, open, openat};

use serde::Deserialize;

use super::{
    Dec, MINUTE, Quote, RETENTION, Result, Value, amm, candle_interval, error, freshness, json,
    quote_query, ranking_row, text, unsupported,
};
use crate::http::Response;

const PAIR: &str = "ETH-USDC";
const VENUE: &str = "uniswap-v2";
const CONTRACT: &str = "0xb4e16d0168e52d35cacd2c6185b44281ec28c9dc";
const BASIS: &str = "block";
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    chain_id: u64,
    contract: String,
    snapshots: Vec<Snapshot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    block_number: u64,
    block_hash: String,
    block_timestamp_ms: i64,
    get_reserves_result: String,
}

struct Observation {
    number: u64,
    hash: String,
    time: i64,
    pool: amm::Pool,
}

pub(crate) struct Replay {
    history: Vec<Observation>,
}

impl Replay {
    pub(super) fn load(root: &Path, name: &OsStr, now: i64) -> Result<Self> {
        const FILENAME: &str = "market-replay.json";
        if name != OsStr::new(FILENAME) {
            return Err("GLITCH_MARKET_REPLAY_FILE must be market-replay.json".into());
        }
        let directory = open(
            root,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| "cannot open market replay data root")?;
        let file = File::from(
            openat(
                &directory,
                FILENAME,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map_err(|_| "cannot open market replay file")?,
        );
        if !file
            .metadata()
            .map_err(|_| "cannot inspect market replay file")?
            .is_file()
        {
            return Err("market replay requires a regular file".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "cannot read market replay file")?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("market replay exceeds 1 MiB".into());
        }
        Self::parse(&bytes, now).map_err(|_| "invalid market replay capture".into())
    }

    fn parse(bytes: &[u8], now: i64) -> Result<Self> {
        let capture: Capture = serde_json::from_slice(bytes)?;
        if capture.chain_id != 1
            || !capture.contract.eq_ignore_ascii_case(CONTRACT)
            || !(1..=1440).contains(&capture.snapshots.len())
        {
            return Err("invalid mainnet Uniswap V2 replay capture".into());
        }

        let mut history: Vec<Observation> = Vec::new();
        for snapshot in capture.snapshots {
            let time = snapshot.block_timestamp_ms;
            if time <= 0
                || time > now
                || time % 1000 != 0
                || snapshot.block_number == 0
                || !snapshot.block_hash.strip_prefix("0x").is_some_and(|hash| {
                    hash.len() == 64
                        && hash.bytes().all(|c| c.is_ascii_hexdigit())
                        && hash.bytes().any(|c| c != b'0')
                })
                || history.last().is_some_and(|previous| {
                    time <= previous.time || snapshot.block_number <= previous.number
                })
            {
                return Err("invalid or unordered replay block".into());
            }
            let pool = reserves(&snapshot.get_reserves_result, time)?;
            history.push(Observation {
                number: snapshot.block_number,
                hash: snapshot.block_hash,
                time,
                pool,
            });
        }
        Ok(Self { history })
    }

    fn latest(&self) -> Result<&Observation> {
        self.history
            .last()
            .ok_or_else(|| "empty market replay".into())
    }

    pub(super) fn route(&self, path: &str, query: &str, now: i64) -> Result<Response> {
        let mut response = match path {
            "/api/markets" if query.is_empty() => json!({
                "markets": [{"pair": PAIR, "base": "ETH", "quote": "USDC", "venues": [{
                    "id": VENUE, "kind": "amm", "symbol": "WETH/USDC",
                    "name": "Uniswap V2", "instrument": "spot", "native_quote_currency": "USDC",
                }]}],
                "retention_ms": RETENTION, "quote_sample_ms": MINUTE,
                "comparison": "Captured Ethereum mainnet WETH/USDC reserves. History ends at the newest captured block.",
            }),
            "/api/markets/ETH-USDC/quotes" => {
                let Some((size, window)) = quote_query(query) else {
                    return Ok(error(
                        400,
                        "expected positive base size and window=5m,15m,1h,4h,24h",
                    ));
                };
                self.quotes(size, window, now)?
            }
            "/api/markets/ETH-USDC/depth" if query.is_empty() => self.depth(now)?,
            "/api/markets/ETH-USDC/venues/uniswap-v2/book" if query.is_empty() => {
                self.ladder(now)?
            }
            "/api/markets/ETH-USDC/venues/uniswap-v2/candles" => {
                if query
                    .strip_prefix("interval=")
                    .and_then(candle_interval)
                    .is_none()
                {
                    return Ok(error(400, "expected interval=5m,15m,1h,4h"));
                }
                unsupported()
            }
            "/api/markets/ETH-USDC/venues/uniswap-v2/stats"
            | "/api/markets/ETH-USDC/venues/uniswap-v2/trades"
                if query.is_empty() =>
            {
                unsupported()
            }
            "/api/markets"
            | "/api/markets/ETH-USDC/depth"
            | "/api/markets/ETH-USDC/venues/uniswap-v2/book"
            | "/api/markets/ETH-USDC/venues/uniswap-v2/stats"
            | "/api/markets/ETH-USDC/venues/uniswap-v2/trades" => {
                return Ok(error(400, "resource does not accept query parameters"));
            }
            _ => return Ok(error(404, "unknown market route")),
        };
        let fields = response
            .as_object_mut()
            .ok_or("invalid market replay response")?;
        drop(fields.insert("mock".into(), Value::Bool(false)));
        Ok((200, response))
    }

    fn ladder(&self, now: i64) -> Result<Value> {
        let observation = self.latest()?;
        let pool = &observation.pool;
        let quotes = amm::SIZES.into_iter().map(|size| {
            let (bid, ask) = quote(pool, Dec::parse(size)?)?;
            Ok(json!({"size": size, "source_time_ms": observation.time, "bid": bid.view(), "ask": ask.view()}))
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({
            "status": freshness(observation.time, now), "source_time_ms": observation.time,
            "time_basis": BASIS, "block": format!("0x{:x}", observation.number),
            "block_hash": observation.hash, "chain_id": 1, "pool": CONTRACT,
            "fee": fee(), "quotes": quotes,
            "base_reserve": text(pool.base), "quote_reserve": text(pool.counter),
            "curve": "constant_product",
        }))
    }

    fn quotes(&self, size: Dec, window: i64, now: i64) -> Result<Value> {
        let latest = self.latest()?;
        let mid = latest.pool.mid()?;
        let first = (latest.time / MINUTE * MINUTE - window + MINUTE).max(0);
        let mut history = self
            .history
            .iter()
            .filter(|row| row.time >= first)
            .peekable();
        let mut points = Vec::new();
        for minute in (first..=latest.time).step_by(MINUTE as usize) {
            let mut observed = None;
            while history.peek().is_some_and(|row| row.time < minute + MINUTE) {
                observed = history.next();
            }
            let (bid, ask) = match observed {
                Some(row) => quote(&row.pool, size)?,
                None => (Quote::Unavailable("missing"), Quote::Unavailable("missing")),
            };
            points.push(json!({
                "sample_time_ms": observed.map_or(minute, |row| row.time),
                "source_time_ms": observed.map(|row| row.time), "time_basis": BASIS,
                "bid": bid.view(), "ask": ask.view(),
            }));
        }
        let mut ranking = Vec::new();
        if freshness(latest.time, now) == "ok"
            && let (Quote::Priced { net: bid, .. }, Quote::Priced { net: ask, .. }) =
                quote(&latest.pool, size)?
        {
            ranking.push(ranking_row(VENUE, latest.time, bid, ask, mid)?.1);
        }
        Ok(json!({
            "pair": PAIR, "size": text(size), "window_ms": window,
            "reference_mid": reference(latest, now, mid),
            "venues": [{"venue": VENUE, "fee": fee(), "points": points}], "ranking": ranking,
        }))
    }

    fn depth(&self, now: i64) -> Result<Value> {
        let latest = self.latest()?;
        let mid = latest.pool.mid()?;
        Ok(json!({
            "pair": PAIR, "captured": true, "reference_mid": reference(latest, now, mid),
            "venues": [{
                "venue": VENUE, "status": freshness(latest.time, now),
                "source_time_ms": latest.time, "time_basis": BASIS, "fee": fee(),
                "bids": latest.pool.depth_side(mid, false)?, "asks": latest.pool.depth_side(mid, true)?,
            }],
        }))
    }
}

fn reserves(result: &str, time: i64) -> Result<amm::Pool> {
    let words = result
        .strip_prefix("0x")
        .filter(|hex| hex.len() == 192 && hex.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("invalid getReserves ABI result")?;
    let atomic = |word: &str, digits: usize| -> Result<u128> {
        let (padding, value) = word.split_at(64 - digits);
        if !padding.bytes().all(|c| c == b'0') {
            return Err("nonzero getReserves ABI padding".into());
        }
        Ok(u128::from_str_radix(value, 16)?)
    };
    let (words, _) = words.as_bytes().as_chunks::<64>();
    let mut words = words.iter();
    let mut next = |digits| -> Result<u128> {
        let word = words.next().ok_or("missing getReserves ABI word")?;
        atomic(std::str::from_utf8(word)?, digits)
    };
    let usdc = next(28)?;
    let weth = next(28)?;
    // The third ABI word is the pool's wrapping last-update clock, not the
    // timestamp of this observation.
    let _last_update = next(8)?;
    if usdc == 0 || weth == 0 {
        return Err("empty Uniswap V2 reserves".into());
    }
    let pool = amm::Pool::new(
        Dec::parse(&format!("{weth}e-18"))?,
        Dec::parse(&format!("{usdc}e-6"))?,
        Dec::parse("30")?,
        time,
    )?;
    if !pool.mid()?.compare(&Dec::parse("0")?).is_gt() {
        return Err("Uniswap V2 reserve ratio below display precision".into());
    }
    Ok(pool)
}

fn quote(pool: &amm::Pool, size: Dec) -> Result<(Quote, Quote)> {
    let (bid, ask) = pool.quote(size)?;
    let zero = Dec::parse("0")?;
    let display = |side| match side {
        Quote::Priced { net, .. } if !net.compare(&zero).is_gt() => Quote::Unavailable("missing"),
        side => side,
    };
    Ok((display(bid), display(ask)))
}

fn fee() -> Value {
    json!({"kind": "pool_input_fee", "bps": "30",
        "label": "Indicative Uniswap V2 curve · 30 bps pool fee · excludes gas and atomic rounding"})
}

fn reference(latest: &Observation, now: i64, mid: Dec) -> Value {
    json!({"venue": VENUE, "price": text(mid), "source_time_ms": latest.time,
        "time_basis": BASIS, "status": freshness(latest.time, now)})
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_767_225_600_000;

    fn snapshot(number: u64, time: i64, usdc: u128) -> Value {
        let weth = 1_000_000_000_000_000_000_000_u128;
        json!({
            "block_number": number, "block_hash": format!("0x{number:064x}"),
            "block_timestamp_ms": time,
            "get_reserves_result": format!("0x{usdc:064x}{weth:064x}{:064x}", 0),
        })
    }

    fn capture(rows: Vec<Value>) -> Value {
        json!({"chain_id": 1, "contract": CONTRACT, "snapshots": rows})
    }

    #[test]
    fn replay_load_confines_capture_and_hides_decoder_values() -> Result<()> {
        let root = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let capture_path = root.path().join("market-replay.json");
        let outside_path = outside.path().join("market-replay.json");
        let bytes = serde_json::to_vec(&capture(vec![snapshot(20, START, 2_500_000_000_000)]))?;
        std::fs::write(&outside_path, &bytes)?;
        std::os::unix::fs::symlink(&outside_path, &capture_path)?;
        assert!(Replay::load(root.path(), OsStr::new("market-replay.json"), START).is_err());
        assert!(Replay::load(root.path(), outside_path.as_os_str(), START).is_err());
        assert!(Replay::load(root.path(), OsStr::new("../market-replay.json"), START).is_err());
        std::fs::remove_file(&capture_path)?;

        std::fs::write(&capture_path, br#"{"chain_id":"private-fixture-value"}"#)?;
        let error = Replay::load(root.path(), OsStr::new("market-replay.json"), START)
            .err()
            .ok_or("malformed fixture was accepted")?;
        assert_eq!(error.to_string(), "invalid market replay capture");
        std::fs::write(capture_path, bytes)?;
        assert!(Replay::load(root.path(), OsStr::new("market-replay.json"), START).is_ok());
        Ok(())
    }

    #[test]
    fn captured_routes_keep_missing_minutes_and_stale_blocks_visible() -> Result<()> {
        let first = START + 12_000;
        let newest = START + 132_000;
        let body = capture(vec![
            snapshot(20, first, 2_500_000_000_000),
            snapshot(21, newest, 2_600_000_000_000),
        ]);
        let data = Replay::parse(&serde_json::to_vec(&body)?, newest)?;
        let (_, catalog) = data.route("/api/markets", "", newest)?;
        assert_eq!(
            catalog.pointer("/markets/0/venues/0/id"),
            Some(&json!(VENUE))
        );
        assert_eq!(catalog.get("mock"), Some(&json!(false)));

        let (_, book) = data.route("/api/markets/ETH-USDC/venues/uniswap-v2/book", "", newest)?;
        assert_eq!(book.get("mock"), Some(&json!(false)));
        assert_eq!(book.get("block"), Some(&json!("0x15")));
        assert_eq!(book.get("source_time_ms"), Some(&json!(newest)));
        assert_eq!(
            book.pointer("/quotes/2/bid/gross_price"),
            Some(&json!("2597.40259740"))
        );

        let later = newest + 180_000;
        let (_, quotes) = data.route("/api/markets/ETH-USDC/quotes", "size=1&window=5m", later)?;
        assert_eq!(
            quotes.pointer("/venues/0/points/2/source_time_ms"),
            Some(&json!(first))
        );
        assert_eq!(
            quotes.pointer("/venues/0/points/3/bid/status"),
            Some(&json!("missing"))
        );
        assert_eq!(
            quotes.pointer("/venues/0/points/3/source_time_ms"),
            Some(&Value::Null)
        );
        assert_eq!(
            quotes.pointer("/venues/0/points/4/source_time_ms"),
            Some(&json!(newest))
        );
        assert_eq!(
            quotes.pointer("/venues/0/points/4/ask/status"),
            Some(&json!("ok"))
        );
        assert_eq!(quotes.get("ranking"), Some(&json!([])));
        let (_, depth) = data.route("/api/markets/ETH-USDC/depth", "", later)?;
        assert_eq!(
            depth.pointer("/reference_mid/status"),
            Some(&json!("stale"))
        );
        assert_eq!(
            depth.pointer("/reference_mid/price"),
            Some(&json!("2600.00000000"))
        );
        assert_eq!(
            depth.pointer("/venues/0/asks/0/cumulative_size"),
            Some(&json!("0.01"))
        );
        for (resource, query) in [("trades", ""), ("stats", ""), ("candles", "interval=1h")] {
            let (_, result) = data.route(
                &format!("/api/markets/ETH-USDC/venues/uniswap-v2/{resource}"),
                query,
                newest,
            )?;
            assert_eq!(result.get("status"), Some(&json!("not_supported")));
        }
        Ok(())
    }

    #[test]
    fn small_pool_depth_stops_before_reserve_exhaustion() -> Result<()> {
        let atomic_weth = 10_000_000_000_000_001_u128;
        let pool = reserves(
            &format!("0x{:064x}{atomic_weth:064x}{:064x}", 26_000_000, 0),
            START,
        )?;
        let asks = pool.depth_side(pool.mid()?, true)?;
        assert_eq!(asks.len(), 1);
        assert_eq!(
            asks.first().and_then(|row| row.get("cumulative_size")),
            Some(&json!("0.01"))
        );
        let (_, ask) = quote(&pool, Dec::parse("1")?)?;
        assert_eq!(ask.view().get("status"), Some(&json!("insufficient_depth")));
        Ok(())
    }

    #[test]
    fn capture_rejects_bad_identity_order_and_abi() -> Result<()> {
        let row = || snapshot(20, START, 2_500_000_000_000);
        let mut wrong_chain = capture(vec![row()]);
        *wrong_chain
            .get_mut("chain_id")
            .ok_or("missing chain field")? = json!(10);
        let mut wrong_pool = capture(vec![row()]);
        *wrong_pool.get_mut("contract").ok_or("missing pool field")? = json!("0x00");
        let mut invalid_abi = row();
        *invalid_abi
            .get_mut("get_reserves_result")
            .ok_or("missing reserves field")? =
            json!(format!("0x{1:064x}{1:064x}{0:064x}", 1_u64 << 32, 1));
        for invalid in [
            wrong_chain,
            wrong_pool,
            capture(vec![row(), row()]),
            capture(vec![snapshot(21, START + 12_000, 1)]),
            capture(vec![snapshot(20, START, 0)]),
            capture(vec![invalid_abi]),
        ] {
            assert!(Replay::parse(&serde_json::to_vec(&invalid)?, START).is_err());
        }
        Ok(())
    }
}
