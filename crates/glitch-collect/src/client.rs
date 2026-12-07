use crate::pacing::Pacer;
use crate::wire::decode;
use crate::{BudgetScope, Error, InfoRequest};
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::{CONTENT_TYPE, RETRY_AFTER};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

#[path = "solana.rs"]
pub mod solana;

const MAX_BYTES: usize = 16 * 1024 * 1024;
const LEADERBOARD: &str = "https://stats-data.hyperliquid.xyz/Mainnet/leaderboard";

#[derive(Clone, Copy)]
pub enum Network {
    Mainnet,
    Testnet,
}

impl Network {
    fn info(self) -> &'static str {
        match self {
            Self::Mainnet => "https://api.hyperliquid.xyz/info",
            Self::Testnet => "https://api.hyperliquid-testnet.xyz/info",
        }
    }
}

#[derive(Clone, Copy)]
enum Halt {
    RateLimited,
    GeoBlocked,
}

/// A synchronous public collection run. HTTP 429 or 451 latches the run shut.
/// Create one client per run, sharing it between nested budget scopes.
pub struct PublicClient {
    http: Client,
    endpoint: String,
    pacer: Pacer,
    halt: Option<Halt>,
}

impl PublicClient {
    pub fn new(network: Network) -> Result<Self, Error> {
        Self::with_endpoint(network.info().to_owned(), Pacer::shared()?)
    }

    fn with_endpoint(endpoint: String, pacer: Pacer) -> Result<Self, Error> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .build()?;
        Ok(Self {
            http,
            endpoint,
            pacer,
            halt: None,
        })
    }

    pub fn post(
        &mut self,
        request: &InfoRequest<'_>,
        scope: &mut BudgetScope<'_>,
    ) -> Result<Value, Error> {
        let builder = self.http.post(&self.endpoint).body(request.body()?);
        self.send(builder, request.weight(), scope)
    }

    /// Fetch the public mainnet leaderboard with the same shared allowance.
    pub fn leaderboard(&mut self, scope: &mut BudgetScope<'_>) -> Result<Value, Error> {
        self.send(self.http.get(LEADERBOARD), 20, scope)
    }

    fn send(
        &mut self,
        builder: RequestBuilder,
        weight: u64,
        scope: &mut BudgetScope<'_>,
    ) -> Result<Value, Error> {
        Ok(decode(&self.send_bytes(builder, weight, scope)?)?)
    }

    fn post_json_bytes(
        &mut self,
        body: Vec<u8>,
        weight: u64,
        scope: &mut BudgetScope<'_>,
    ) -> Result<Vec<u8>, Error> {
        self.send_bytes(self.http.post(&self.endpoint).body(body), weight, scope)
    }

    fn send_bytes(
        &mut self,
        builder: RequestBuilder,
        weight: u64,
        scope: &mut BudgetScope<'_>,
    ) -> Result<Vec<u8>, Error> {
        match self.halt {
            Some(Halt::RateLimited) => return Err(Error::RateLimited),
            Some(Halt::GeoBlocked) => return Err(Error::GeoBlocked),
            None => {}
        }
        self.pacer.admit(weight, scope)?;
        let response = builder.header(CONTENT_TYPE, "application/json").send()?;
        let status = response.status();
        match status.as_u16() {
            429 => {
                self.halt = Some(Halt::RateLimited);
                let header = response
                    .headers()
                    .get(RETRY_AFTER)
                    .map(|value| value.to_str().unwrap_or(""));
                self.pacer.cooldown(header)?;
                return Err(Error::RateLimited);
            }
            451 => {
                self.halt = Some(Halt::GeoBlocked);
                return Err(Error::GeoBlocked);
            }
            number if !status.is_success() => return Err(Error::HttpStatus(number)),
            _ => {}
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::ResponseTooLarge);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
#[path = "client_test.rs"]
mod tests;
