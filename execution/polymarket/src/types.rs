use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub struct ApiCredentials {
    pub api_key: String,
    pub secret: String,
    pub passphrase: String,
}

impl fmt::Debug for ApiCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiCredentials")
            .field("api_key", &"[REDACTED]")
            .field("secret", &"[REDACTED]")
            .field("passphrase", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone)]
pub struct PolymarketConfig {
    pub host: String,
    pub chain_id: u64,
    pub private_key: String,
    pub credentials: ApiCredentials,
    pub funder: String,
    pub signature_type: SignatureType,
}

impl fmt::Debug for PolymarketConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PolymarketConfig")
            .field("host", &self.host)
            .field("chain_id", &self.chain_id)
            .field("private_key", &"[REDACTED]")
            .field("credentials", &self.credentials)
            .field("funder", &self.funder)
            .field("signature_type", &self.signature_type)
            .finish()
    }
}

impl PolymarketConfig {
    pub fn polygon(
        private_key: String,
        credentials: ApiCredentials,
        funder: String,
    ) -> Self {
        Self {
            host: "https://clob.polymarket.com".into(),
            chain_id: 137,
            private_key,
            credentials,
            funder,
            signature_type: SignatureType::GnosisSafe,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureType {
    Eoa = 0,
    PolyProxy = 1,
    GnosisSafe = 2,
}

// --- CLOB API request/response types ---

#[derive(Debug, Serialize)]
pub struct ClobOrderPayload {
    pub order: SignedOrder,
    #[serde(rename = "orderType")]
    pub order_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_only: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedOrder {
    pub salt: String,
    pub maker: String,
    pub signer: String,
    pub taker: String,
    #[serde(rename = "tokenId")]
    pub token_id: String,
    #[serde(rename = "makerAmount")]
    pub maker_amount: String,
    #[serde(rename = "takerAmount")]
    pub taker_amount: String,
    pub expiration: String,
    pub nonce: String,
    #[serde(rename = "feeRateBps")]
    pub fee_rate_bps: String,
    pub side: String,
    #[serde(rename = "signatureType")]
    pub signature_type: u8,
    pub signature: String,
}

#[derive(Debug, Deserialize)]
pub struct ClobOrderResponse {
    #[serde(rename = "orderID", default)]
    pub order_id: String,
    #[serde(default)]
    pub status: String,
    #[serde(rename = "errorMsg", default)]
    pub error_msg: Option<String>,
    #[serde(rename = "errorCode", default)]
    pub error_code: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ClobOpenOrder {
    pub id: String,
    #[serde(rename = "asset_id")]
    pub token_id: String,
    pub side: String,
    pub price: String,
    pub original_size: String,
    pub size_matched: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct HeartbeatResponse {
    pub heartbeat_id: String,
}

// --- User WebSocket types ---

#[derive(Debug, Clone, Deserialize)]
pub struct UserTradeEvent {
    pub id: String,
    #[serde(default)]
    pub market: String,
    #[serde(default)]
    pub asset_id: String,
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub size: String,
    #[serde(default)]
    pub price: String,
    #[serde(default)]
    pub status: String,
    #[serde(rename = "type", default)]
    pub event_type: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserOrderEvent {
    pub id: String,
    #[serde(default)]
    pub market: String,
    #[serde(default)]
    pub asset_id: String,
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub price: String,
    #[serde(default)]
    pub original_size: String,
    #[serde(default)]
    pub size_matched: String,
    #[serde(rename = "type", default)]
    pub event_type: String,
}

#[derive(Debug, Clone)]
pub enum UserEvent {
    Trade(UserTradeEvent),
    Order(UserOrderEvent),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_creds() -> ApiCredentials {
        ApiCredentials {
            api_key: "real-api-key".into(),
            secret: "real-secret".into(),
            passphrase: "real-passphrase".into(),
        }
    }

    #[test]
    fn api_credentials_debug_redacts_all_fields() {
        let creds = make_creds();
        let output = format!("{:?}", creds);
        assert!(!output.contains("real-api-key"), "api_key must be redacted");
        assert!(!output.contains("real-secret"), "secret must be redacted");
        assert!(!output.contains("real-passphrase"), "passphrase must be redacted");
        assert!(output.contains("[REDACTED]"));
    }

    #[test]
    fn polymarket_config_debug_redacts_secrets() {
        let config = PolymarketConfig::polygon(
            "real-private-key".into(),
            make_creds(),
            "0xfunder".into(),
        );
        let output = format!("{:?}", config);
        assert!(!output.contains("real-private-key"), "private_key must be redacted");
        assert!(!output.contains("real-api-key"), "credentials.api_key must be redacted");
        assert!(!output.contains("real-secret"), "credentials.secret must be redacted");
        assert!(!output.contains("real-passphrase"), "credentials.passphrase must be redacted");
        assert!(output.contains("[REDACTED]"));
        // non-secret fields should still be visible
        assert!(output.contains("0xfunder"));
        assert!(output.contains("clob.polymarket.com"));
    }
}
