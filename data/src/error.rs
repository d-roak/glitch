use thiserror::Error;

#[derive(Debug, Error)]
pub enum DataError {
    #[error("websocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    #[error("json parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("connection closed")]
    ConnectionClosed,

    #[error("max reconnect attempts ({0}) exhausted")]
    MaxReconnects(u32),

    #[error("url parse error: {0}")]
    Url(#[from] url::ParseError),

    #[error("rpc error: {0}")]
    Rpc(String),

    #[error("abi decode error: {0}")]
    AbiDecode(String),

    #[error("{0}")]
    Other(String),
}
