use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use glitch_data_core::error::DataError;

const REST_URL: &str = "https://clob.polymarket.com";

pub struct HistoryClient {
    client: reqwest::Client,
    base_url: String,
}

impl HistoryClient {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .expect("failed to build reqwest client"),
            base_url: REST_URL.to_string(),
        }
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .expect("failed to build reqwest client"),
            base_url: base_url.into(),
        }
    }

    /// Fetch all binary markets, optionally filtered by category and/or resolution cutoff.
    pub async fn fetch_markets(
        &self,
        category: Option<&str>,
        resolve_before: Option<DateTime<Utc>>,
    ) -> Result<Vec<Market>, DataError> {
        let mut all = Vec::new();
        let mut next_cursor: Option<String> = None;

        loop {
            let mut params: Vec<String> = Vec::new();
            if let Some(ref cursor) = next_cursor {
                params.push(format!("next_cursor={cursor}"));
            }
            if let Some(cat) = category {
                params.push(format!("category={cat}"));
            }
            let url = if params.is_empty() {
                format!("{}/markets", self.base_url)
            } else {
                format!("{}/markets?{}", self.base_url, params.join("&"))
            };

            debug!(url = %url, "fetching markets page");

            let resp: MarketsPage = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| DataError::Other(e.to_string()))?
                .json()
                .await
                .map_err(|e| DataError::Other(e.to_string()))?;

            for market in resp.data {
                if let Some(cutoff) = resolve_before {
                    if let Some(ref end_iso) = market.end_date_iso {
                        if let Ok(end_dt) = end_iso.parse::<DateTime<Utc>>() {
                            if end_dt > cutoff {
                                continue;
                            }
                        }
                    }
                }
                all.push(market);
            }

            // "LTE=" is base64 for "-1" — Polymarket's sentinel for "no more pages"
            match resp.next_cursor {
                Some(c) if !c.is_empty() && c != "LTE=" => next_cursor = Some(c),
                _ => break,
            }
        }

        Ok(all)
    }

    /// Fetch candlestick price history for a condition (market) ID.
    ///
    /// `fidelity` is the candle interval in minutes (e.g. 1, 5, 60, 1440).
    pub async fn fetch_price_history(
        &self,
        condition_id: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        fidelity: u32,
    ) -> Result<Vec<Candle>, DataError> {
        let url = format!(
            "{}/prices-history?market={}&startTs={}&endTs={}&fidelity={}",
            self.base_url,
            condition_id,
            start.timestamp(),
            end.timestamp(),
            fidelity,
        );

        debug!(url = %url, "fetching price history");

        let resp: PriceHistoryResponse = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| DataError::Other(e.to_string()))?
            .json()
            .await
            .map_err(|e| DataError::Other(e.to_string()))?;

        Ok(resp.history)
    }

    /// Fetch historical trades for a market (condition ID), optionally filtered to a token (asset ID).
    ///
    /// Paginates automatically until the full requested time range is covered.
    pub async fn fetch_trades(
        &self,
        condition_id: &str,
        asset_id: Option<&str>,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<HistoricalTrade>, DataError> {
        let mut all = Vec::new();
        let mut next_cursor: Option<String> = None;

        loop {
            let mut url = format!("{}/trades?market={}", self.base_url, condition_id);

            if let Some(ref cursor) = next_cursor {
                url.push_str(&format!("&next_cursor={cursor}"));
            }
            if let Some(aid) = asset_id {
                url.push_str(&format!("&asset_id={aid}"));
            }

            debug!(url = %url, "fetching trades page");

            let resp: TradesPage = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| DataError::Other(e.to_string()))?
                .json()
                .await
                .map_err(|e| DataError::Other(e.to_string()))?;

            let mut done = false;
            for trade in resp.data {
                // Trades come newest-first; stop once we go before the requested start
                if let Some(ref ts_str) = trade.match_time {
                    match ts_str.parse::<DateTime<Utc>>() {
                        Ok(t) if t < start => {
                            done = true;
                            break;
                        }
                        Ok(t) if t > end => continue,
                        Ok(_) => {}
                        Err(_) => {
                            warn!(ts = %ts_str, "could not parse trade match_time, including anyway");
                        }
                    }
                }
                all.push(trade);
            }

            if done {
                break;
            }

            match resp.next_cursor {
                Some(c) if !c.is_empty() && c != "LTE=" => next_cursor = Some(c),
                _ => break,
            }
        }

        Ok(all)
    }
}

// ── API response types ──────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct MarketsPage {
    data: Vec<Market>,
    next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Market {
    pub condition_id: String,
    pub question: String,
    pub end_date_iso: Option<String>,
    pub category: Option<String>,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub tokens: Vec<Token>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub token_id: String,
    pub outcome: String,
}

#[derive(Debug, Deserialize)]
struct PriceHistoryResponse {
    history: Vec<Candle>,
}

/// One candle from the Polymarket price-history endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candle {
    /// Unix timestamp (seconds).
    pub t: i64,
    /// Mid price at this interval.
    pub p: f64,
}

#[derive(Debug, Deserialize)]
struct TradesPage {
    data: Vec<HistoricalTrade>,
    next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalTrade {
    pub id: Option<String>,
    pub taker_order_id: Option<String>,
    pub market: Option<String>,
    pub asset_id: Option<String>,
    pub side: Option<String>,
    pub size: Option<Decimal>,
    pub price: Option<Decimal>,
    pub status: Option<String>,
    pub match_time: Option<String>,
    pub outcome: Option<String>,
    pub transaction_hash: Option<String>,
}
