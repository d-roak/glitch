use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExecutionError {
    #[error("order rejected: {0}")]
    OrderRejected(String),

    #[error("order not found: {0}")]
    OrderNotFound(String),

    #[error("authentication error: {0}")]
    Auth(String),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("websocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid tick size: price {price} does not conform to tick size {tick_size}")]
    InvalidTickSize { price: String, tick_size: String },

    #[error("heartbeat failed: {0}")]
    HeartbeatFailed(String),

    #[error("risk check failed: {0}")]
    RiskViolated(String),

    #[error("{0}")]
    Other(String),
}
