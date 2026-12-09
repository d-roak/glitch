//! Hyperliquid execution boundary.
#![forbid(unsafe_code)]

mod order_response;

pub use glitch_risk::account::Side;
pub use order_response::{OrderOutcome, OrderResponseError, TimeInForce, parse_order_response};

pub mod btc_replay;
pub mod websocket;
