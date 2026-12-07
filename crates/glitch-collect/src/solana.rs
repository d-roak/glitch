//! Finalized public RPC collection for offline Solana token-safety replay.

use crate::pacing::Pacer;
use crate::{BudgetScope, Error, PublicClient};
use glitch_data::solana::is_pubkey;
use reqwest::Url;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Write;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// The independent Solana pacer permits at most 40 attempts in 60 seconds
// across glitch processes (shared limit 240, each request costs six).
const REQUEST_WEIGHT: u64 = 6;

#[derive(Clone, Copy)]
enum ReadMethod {
    AccountInfo,
    TokenSupply,
    TokenLargestAccounts,
}

impl ReadMethod {
    const ALL: [Self; 3] = [
        Self::AccountInfo,
        Self::TokenSupply,
        Self::TokenLargestAccounts,
    ];

    fn request(self, mint: &str) -> Value {
        let (id, method, config) = match self {
            Self::AccountInfo => (
                1,
                "getAccountInfo",
                json!({"commitment": "finalized", "encoding": "base64"}),
            ),
            Self::TokenSupply => (2, "getTokenSupply", json!({"commitment": "finalized"})),
            Self::TokenLargestAccounts => (
                3,
                "getTokenLargestAccounts",
                json!({"commitment": "finalized"}),
            ),
        };
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": [mint, config]})
    }
}

#[derive(Serialize)]
struct Record<'a> {
    endpoint: &'a str,
    received_unix_ms: u64,
    request: &'a Value,
    response: &'a str,
}

/// One bounded collection run. Each UTF-8 HTTP success response is flushed
/// to the caller's JSONL archive with its request and receipt time before
/// JSON-RPC validation. The caller retains the archive and any terminal error.
pub struct SolanaRecorder {
    transport: PublicClient,
    endpoint: String,
    budget_exhausted: bool,
    interval: Duration,
    last_attempt: Option<Instant>,
}

impl SolanaRecorder {
    /// Select a free public HTTPS endpoint with support for all three reads.
    /// Use the provider's published limits to set the minimum attempt interval.
    /// The public Solana cluster endpoints may disable largest-accounts reads.
    pub fn new(endpoint: &str, interval: Duration) -> Result<Self, Error> {
        let url = Url::parse(endpoint).map_err(|_| Error::InvalidSolanaRequest)?;
        if url.scheme() != "https"
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || interval < Duration::from_millis(250)
        {
            return Err(Error::InvalidSolanaRequest);
        }
        let transport = PublicClient::with_endpoint(
            url.to_string(),
            Pacer::shared_file("solana-public-rpc-rate-limit.json")?,
        )?;
        Ok(Self {
            transport,
            endpoint: url.to_string(),
            budget_exhausted: false,
            interval,
            last_attempt: None,
        })
    }

    /// Append the three responses for a mint. No arbitrary method names or
    /// request bodies enter through this API.
    pub fn record(
        &mut self,
        mint: &str,
        scope: &mut BudgetScope<'_>,
        archive: &mut impl Write,
    ) -> Result<(), Error> {
        if self.budget_exhausted {
            return Err(Error::BudgetExhausted);
        }
        if !is_pubkey(mint) {
            return Err(Error::InvalidSolanaRequest);
        }
        for method in ReadMethod::ALL {
            if let Some(last) = self.last_attempt {
                std::thread::sleep(self.interval.saturating_sub(last.elapsed()));
            }
            let request = method.request(mint);
            let result = self.transport.post_json_bytes(
                serde_json::to_vec(&request)?,
                REQUEST_WEIGHT,
                scope,
            );
            self.last_attempt = Some(Instant::now());
            if matches!(result, Err(Error::BudgetExhausted)) {
                self.budget_exhausted = true;
            }
            let bytes = result?;
            let received_unix_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|elapsed| elapsed.as_millis().try_into().ok())
                .ok_or(Error::InvalidReceiptTime)?;
            let response = std::str::from_utf8(&bytes).map_err(|_| Error::InvalidSolanaResponse)?;
            serde_json::to_writer(
                &mut *archive,
                &Record {
                    endpoint: &self.endpoint,
                    received_unix_ms,
                    request: &request,
                    response,
                },
            )?;
            archive.write_all(b"\n")?;
            archive.flush()?;
            let reply = crate::wire::decode(&bytes)?;
            if reply.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
                || reply.get("id") != request.get("id")
                || reply.get("error").is_some()
                || reply.get("result").is_none()
            {
                return Err(Error::InvalidSolanaResponse);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "solana_test.rs"]
mod tests;
