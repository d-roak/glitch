//! Bounded DEX Screener snapshots of a fixed Solana pool cohort.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Write,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use glitch_canon::sha256_hex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    BudgetScope, Error, PublicClient, RequestBudget,
    client::{RawResponse, epoch_ms},
    wire::decode,
};

pub use crate::client::solana_safety::SolanaRecorder;

mod discovery;

const ROOT: &str = "https://api.dexscreener.com/latest/dex/pairs/solana";
const CADENCE: Duration = Duration::from_secs(300);
const SLOTS: u64 = 288;

fn validate(pools: &[String], budget: u16) -> Result<(), Error> {
    if !(1..=3).contains(&pools.len())
        || pools.iter().collect::<BTreeSet<_>>().len() != pools.len()
        || !pools.iter().all(|pool| {
            (32..=44).contains(&pool.len())
                && pool.bytes().all(|byte| {
                    b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".contains(&byte)
                })
        })
    {
        return Err(Error::InvalidSolanaPools);
    }
    RequestBudget::new(budget).map(|_| ())
}

fn classify(status: u16, bytes: &[u8], pool: &str) -> &'static str {
    match status {
        429 => return "rate_limited",
        451 => return "geo_blocked",
        404 => return "provider_absent",
        200 => {}
        _ => return "http_error",
    }
    let Ok(payload) = decode(bytes) else {
        return "invalid_response";
    };
    let pair = match payload.get("pairs") {
        Some(Value::Null) => return "provider_absent",
        Some(Value::Array(pairs)) => match pairs.as_slice() {
            [] => return "provider_absent",
            [pair] => pair,
            _ => return "invalid_response",
        },
        _ => return "invalid_response",
    };
    if pair.get("chainId").and_then(Value::as_str) != Some("solana")
        || pair.get("pairAddress").and_then(Value::as_str) != Some(pool)
    {
        return "invalid_response";
    }
    if [
        "/volume/h24",
        "/liquidity/usd",
        "/liquidity/base",
        "/liquidity/quote",
    ]
    .into_iter()
    .all(|path| {
        pair.pointer(path)
            .and_then(Value::as_number)
            .is_some_and(|number| !number.to_string().starts_with('-'))
    }) {
        "snapshot"
    } else {
        "missing_snapshot_fields"
    }
}

#[derive(Serialize)]
struct Manifest {
    schema_version: u32,
    classification: &'static str,
    declared_at_ms: u64,
    cadence_seconds: u64,
    slots: u64,
    pools: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    discovery: bool,
    max_requests: u16,
    status: &'static str,
    live_eligible: bool,
    files: Vec<Value>,
    events: Vec<Value>,
    ended_at_ms: Option<u64>,
    attempts: Option<u16>,
    stopped_at_slot: Option<u64>,
    stopped_at_pool: Option<String>,
    stop_reason: Option<String>,
}

struct Archive {
    path: PathBuf,
    manifest: Manifest,
}

impl Archive {
    fn create(path: &Path, pools: &[String], start: u64, budget: u16) -> Result<Self, Error> {
        fs::DirBuilder::new().mode(0o700).create(path)?;
        let archive = Self {
            path: path.to_owned(),
            manifest: Manifest {
                schema_version: 1,
                classification: "solana_dex_screener_pool_snapshots",
                declared_at_ms: start,
                cadence_seconds: CADENCE.as_secs(),
                slots: SLOTS,
                pools: pools.to_vec(),
                discovery: pools.is_empty(),
                max_requests: budget,
                status: "in_progress",
                live_eligible: false,
                files: Vec::new(),
                events: Vec::new(),
                ended_at_ms: None,
                attempts: None,
                stopped_at_slot: None,
                stopped_at_pool: None,
                stop_reason: None,
            },
        };
        archive.save()?;
        Ok(archive)
    }

    fn save(&self) -> Result<(), Error> {
        let next = self.path.join("manifest.json.tmp");
        let mut file = File::create(&next)?;
        serde_json::to_writer(&mut file, &self.manifest)?;
        file.sync_all()?;
        fs::rename(next, self.path.join("manifest.json"))?;
        Ok(())
    }

    fn record(
        &mut self,
        pool: &str,
        slot: u64,
        started_ms: u64,
        response: &RawResponse,
    ) -> Result<(), Error> {
        let event = classify(response.status, &response.bytes, pool);
        self.record_response(
            json!({
                "kind": "pair_lookup",
                "url": format!("{ROOT}/{pool}"),
                "pool": pool,
                "slot": slot,
                "event": event,
            }),
            started_ms,
            response,
        )?;
        if event != "snapshot" {
            return self.event(pool, slot, event);
        }
        self.save()
    }

    fn record_response(
        &mut self,
        metadata: Value,
        started_ms: u64,
        response: &RawResponse,
    ) -> Result<(), Error> {
        let name = format!("response-{:04}.json", self.manifest.files.len());
        let mut file = File::create_new(self.path.join(&name))?;
        file.write_all(&response.bytes)?;
        file.sync_all()?;
        let mut entry = serde_json::from_value::<serde_json::Map<String, Value>>(metadata)?;
        entry.extend([
            ("name".to_owned(), json!(name)),
            ("request".to_owned(), Value::Null),
            ("started_ms".to_owned(), json!(started_ms)),
            ("received_ms".to_owned(), json!(response.received_ms)),
            ("status".to_owned(), json!(response.status)),
            ("sha256".to_owned(), json!(sha256_hex(&response.bytes))),
            ("bytes".to_owned(), json!(response.bytes.len())),
            ("oversized".to_owned(), json!(false)),
            ("truncated".to_owned(), json!(false)),
        ]);
        self.manifest.files.push(Value::Object(entry));
        Ok(())
    }

    fn discover(
        &mut self,
        mut fetch: impl FnMut(&str) -> Result<RawResponse, Error>,
    ) -> Result<Vec<String>, Error> {
        let mut request = |kind, url| {
            let started_ms = epoch_ms()?;
            let response = fetch(url)?;
            self.record_response(json!({"kind": kind, "url": url}), started_ms, &response)?;
            self.save()?;
            match response.status {
                200 => Ok(response),
                429 => Err(Error::RateLimited),
                451 => Err(Error::GeoBlocked),
                status => Err(Error::HttpStatus(status)),
            }
        };
        let profiles = request("token_profiles", discovery::PROFILES)?;
        let mints = discovery::profile_mints(&profiles.bytes)?;
        if mints.is_empty() {
            return Err(Error::NoDiscoveredSolanaPools);
        }
        let url = format!("{}/{}", discovery::TOKENS, mints.join(","));
        let pairs = request("token_pairs", &url)?;
        let pools = discovery::select_pairs(&pairs.bytes, &mints, pairs.received_ms)?;
        if pools.is_empty() {
            return Err(Error::NoDiscoveredSolanaPools);
        }
        self.manifest.pools.clone_from(&pools);
        self.save()?;
        Ok(pools)
    }

    fn event(&mut self, pool: &str, slot: u64, reason: &str) -> Result<(), Error> {
        self.manifest.events.push(json!({
            "kind": if reason == "provider_absent" { "provider_absence" } else { "gap" },
            "pool": pool,
            "slot": slot,
            "reason": reason,
        }));
        self.save()
    }
}

fn elapsed(started: Instant, wall_start: u64) -> Result<Duration, Error> {
    let wall_ms = epoch_ms()?
        .checked_sub(wall_start)
        .ok_or(Error::InvalidPacing)?;
    Ok(started.elapsed().max(Duration::from_millis(wall_ms)))
}

/// Capture each declared pool on a fixed five-minute grid for 24 hours.
/// The output directory must be new. A stopped run retains its archive.
pub fn capture(output: &Path, pools: &[String], max_requests: u16) -> Result<(), Error> {
    validate(pools, max_requests)?;
    run_capture(output, pools, max_requests)
}

/// Select a cohort from latest Solana token profiles before snapshot collection.
pub fn capture_discovered(output: &Path, max_requests: u16) -> Result<(), Error> {
    run_capture(output, &[], max_requests)
}

fn run_capture(output: &Path, pools: &[String], max_requests: u16) -> Result<(), Error> {
    let mut client = PublicClient::dex_screener()?;
    capture_with(output, pools, max_requests, |url, scope, deadline| {
        let weight = if url == discovery::PROFILES { 4 } else { 1 };
        client.get_raw(url, weight, scope, deadline)
    })
}

fn capture_with(
    output: &Path,
    pools: &[String],
    max_requests: u16,
    mut fetch: impl FnMut(&str, &mut BudgetScope<'_>, Instant) -> Result<RawResponse, Error>,
) -> Result<(), Error> {
    let mut budget = RequestBudget::new(max_requests)?;
    let wall_start = epoch_ms()?;
    let started = Instant::now();
    let mut archive = Archive::create(output, pools, wall_start, max_requests)?;
    let result = (|| {
        let discovered;
        let pools = if pools.is_empty() {
            match archive.discover(|url| {
                let remaining = CADENCE.saturating_sub(elapsed(started, wall_start)?);
                if remaining.is_zero() {
                    return Err(Error::AdmissionDeadline);
                }
                fetch(url, &mut budget.scope(), Instant::now() + remaining)
            }) {
                Ok(pools) => {
                    discovered = pools;
                    &discovered
                }
                Err(error) => {
                    archive.manifest.events.push(json!({
                        "kind": "gap", "slot": 0, "phase": "discovery", "reason": error.to_string(),
                    }));
                    archive.manifest.stopped_at_slot = Some(0);
                    return Err(error);
                }
            }
        } else {
            pools
        };
        for slot in 0..SLOTS {
            let due = Duration::from_secs(slot * CADENCE.as_secs());
            while elapsed(started, wall_start)? < due {
                let wait = due.saturating_sub(elapsed(started, wall_start)?);
                std::thread::sleep(wait.min(Duration::from_secs(1)));
            }
            for pool in pools {
                let remaining = (due + CADENCE).saturating_sub(elapsed(started, wall_start)?);
                if remaining.is_zero() {
                    archive.event(pool, slot, "missed_cadence")?;
                    continue;
                }
                let started_ms = epoch_ms()?;
                let outcome = fetch(
                    &format!("{ROOT}/{pool}"),
                    &mut budget.scope(),
                    Instant::now() + remaining,
                );
                let terminal = match outcome {
                    Ok(response) => {
                        archive.record(pool, slot, started_ms, &response)?;
                        match response.status {
                            429 => Some(Error::RateLimited),
                            451 => Some(Error::GeoBlocked),
                            _ => None,
                        }
                    }
                    Err(
                        error @ (Error::RateLimited | Error::GeoBlocked | Error::BudgetExhausted),
                    ) => {
                        archive.event(pool, slot, &error.to_string())?;
                        Some(error)
                    }
                    Err(
                        error @ (Error::Transport(_)
                        | Error::ResponseRead(_)
                        | Error::ResponseTooLarge
                        | Error::AdmissionDeadline),
                    ) => {
                        archive.event(pool, slot, &error.to_string())?;
                        None
                    }
                    Err(error) => return Err(error),
                };
                if let Some(error) = terminal {
                    archive.manifest.stopped_at_slot = Some(slot);
                    archive.manifest.stopped_at_pool = Some(pool.clone());
                    return Err(error);
                }
            }
        }
        let end = Duration::from_secs(SLOTS * CADENCE.as_secs());
        loop {
            let wait = end.saturating_sub(elapsed(started, wall_start)?);
            if wait.is_zero() {
                break;
            }
            std::thread::sleep(wait.min(Duration::from_secs(1)));
        }
        Ok(())
    })();
    archive.manifest.status = if result.is_ok() {
        "complete"
    } else {
        "stopped"
    };
    archive.manifest.ended_at_ms = Some(epoch_ms()?);
    archive.manifest.attempts = Some(budget.requests());
    if let Err(error) = &result {
        archive.manifest.stop_reason = Some(error.to_string());
    }
    archive.save()?;
    result
}

#[cfg(test)]
mod tests;
