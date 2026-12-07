//! Bounded, read-only public HTTP collection.

#![forbid(unsafe_code)]

pub mod account;
mod client;
pub mod observe;
mod pacing;
pub mod ticks;
mod wire;

pub use client::{Network, PublicClient, solana};
pub use pacing::{BudgetScope, RequestBudget};
pub use wire::{CandleWindow, InfoRequest};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("request budget must be between 1 and 1000")]
    InvalidBudget,
    #[error("public request budget exhausted")]
    BudgetExhausted,
    #[error("invalid public pacing state or wall clock moved backwards")]
    InvalidPacing,
    #[error("cannot locate the shared public pacing state")]
    MissingHome,
    #[error("public collection stopped after HTTP 429")]
    RateLimited,
    #[error("public collection stopped after HTTP 451")]
    GeoBlocked,
    #[error("unexpected public HTTP status {0}")]
    HttpStatus(u16),
    #[error("public JSON response exceeds 16 MiB")]
    ResponseTooLarge,
    #[error("invalid Solana RPC endpoint, interval or mint")]
    InvalidSolanaRequest,
    #[error("Solana RPC response is not a successful matching UTF-8 reply")]
    InvalidSolanaResponse,
    #[error("invalid Solana receipt clock")]
    InvalidReceiptTime,
    #[error(transparent)]
    Transport(#[from] reqwest::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}
