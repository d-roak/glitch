use super::epoch_ms;
use crate::pacing::Pacer;
use crate::{BudgetScope, Error, PublicClient};
use glitch_data::solana::is_pubkey;
use reqwest::Url;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Write;
use std::time::{Duration, Instant};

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

pub struct SolanaRecorder {
    transport: PublicClient,
    endpoint: String,
    budget_exhausted: bool,
    interval: Duration,
    last_attempt: Option<Instant>,
}

impl SolanaRecorder {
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
            let builder = self
                .transport
                .http
                .post(&self.endpoint)
                .body(serde_json::to_vec(&request)?);
            let result = self.transport.send_bytes(builder, REQUEST_WEIGHT, scope);
            self.last_attempt = Some(Instant::now());
            if matches!(result, Err(Error::BudgetExhausted)) {
                self.budget_exhausted = true;
            }
            let bytes = result?;
            let received_unix_ms = epoch_ms()?;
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
#[path = "safety_test.rs"]
mod tests;
