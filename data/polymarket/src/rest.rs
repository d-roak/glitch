use reqwest::Client;

use crate::types::*;

const GAMMA_BASE: &str = "https://gamma-api.polymarket.com";
const CLOB_BASE: &str = "https://clob.polymarket.com";

pub struct GammaClient {
    http: Client,
}

impl GammaClient {
    pub fn new() -> Self {
        Self {
            http: Client::new(),
        }
    }

    pub async fn get_events(
        &self,
        query: &EventQuery,
    ) -> Result<Vec<GammaEvent>, reqwest::Error> {
        let mut params = Vec::new();
        if let Some(v) = query.active {
            params.push(("active", v.to_string()));
        }
        if let Some(v) = query.closed {
            params.push(("closed", v.to_string()));
        }
        if let Some(ref v) = query.slug {
            params.push(("slug", v.clone()));
        }
        if let Some(ref v) = query.tag_id {
            params.push(("tag_id", v.clone()));
        }
        if let Some(ref v) = query.tag_slug {
            params.push(("tag_slug", v.clone()));
        }
        if let Some(ref v) = query.order {
            params.push(("order", v.clone()));
        }
        if let Some(v) = query.ascending {
            params.push(("ascending", v.to_string()));
        }
        if let Some(v) = query.limit {
            params.push(("limit", v.to_string()));
        }
        if let Some(v) = query.offset {
            params.push(("offset", v.to_string()));
        }

        self.http
            .get(format!("{GAMMA_BASE}/events"))
            .query(&params)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn get_markets(
        &self,
        slug: &str,
    ) -> Result<Vec<GammaMarket>, reqwest::Error> {
        self.http
            .get(format!("{GAMMA_BASE}/markets"))
            .query(&[("slug", slug)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }
}

impl Default for GammaClient {
    fn default() -> Self {
        Self::new()
    }
}

pub struct ClobReader {
    http: Client,
}

impl ClobReader {
    pub fn new() -> Self {
        Self {
            http: Client::new(),
        }
    }

    pub async fn get_orderbook(
        &self,
        token_id: &str,
    ) -> Result<OrderbookSnapshot, reqwest::Error> {
        self.http
            .get(format!("{CLOB_BASE}/book"))
            .query(&[("token_id", token_id)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn get_midpoint(
        &self,
        token_id: &str,
    ) -> Result<MidpointResponse, reqwest::Error> {
        self.http
            .get(format!("{CLOB_BASE}/midpoint"))
            .query(&[("token_id", token_id)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn get_spread(
        &self,
        token_id: &str,
    ) -> Result<SpreadResponse, reqwest::Error> {
        self.http
            .get(format!("{CLOB_BASE}/spread"))
            .query(&[("token_id", token_id)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn get_price(
        &self,
        token_id: &str,
        side: &str,
    ) -> Result<PriceResponse, reqwest::Error> {
        self.http
            .get(format!("{CLOB_BASE}/price"))
            .query(&[("token_id", token_id), ("side", side)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn get_last_trade_price(
        &self,
        token_id: &str,
    ) -> Result<LastTradeResponse, reqwest::Error> {
        self.http
            .get(format!("{CLOB_BASE}/last-trade-price"))
            .query(&[("token_id", token_id)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }

    pub async fn get_price_history(
        &self,
        token_id: &str,
        interval: PriceHistoryInterval,
        fidelity: Option<u32>,
    ) -> Result<Vec<PriceHistoryPoint>, reqwest::Error> {
        let mut params = vec![
            ("market".to_string(), token_id.to_string()),
            ("interval".to_string(), interval.as_str().to_string()),
        ];
        if let Some(f) = fidelity {
            params.push(("fidelity".to_string(), f.to_string()));
        }

        self.http
            .get(format!("{CLOB_BASE}/prices-history"))
            .query(&params)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
    }
}

impl Default for ClobReader {
    fn default() -> Self {
        Self::new()
    }
}
