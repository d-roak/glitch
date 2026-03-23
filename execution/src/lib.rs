pub mod error;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use glitch_core::{Side, Venue};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use error::ExecutionError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExecOrderType {
    Gtc,
    Gtd,
    Fok,
    Fak,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderRequest {
    pub token_id: String,
    pub side: Side,
    pub price: Decimal,
    pub size: Decimal,
    pub order_type: ExecOrderType,
    pub expiration: Option<i64>,
    pub post_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderResponse {
    pub order_id: String,
    pub status: String,
    #[serde(default)]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenOrder {
    pub order_id: String,
    pub token_id: String,
    pub side: Side,
    pub price: Decimal,
    pub original_size: Decimal,
    pub size_matched: Decimal,
    pub timestamp: DateTime<Utc>,
}

#[async_trait]
pub trait Broker: Send + Sync {
    fn venue(&self) -> Venue;

    async fn place_order(&self, order: OrderRequest) -> Result<OrderResponse, ExecutionError>;

    async fn cancel_order(&self, order_id: &str) -> Result<(), ExecutionError>;

    async fn cancel_all(&self) -> Result<(), ExecutionError>;

    async fn get_open_orders(&self) -> Result<Vec<OpenOrder>, ExecutionError>;
}
