//! Errors surfaced by the aggregator. Connector + broker failures are
//! wrapped so callers can distinguish "no route for this asset" from
//! "the venue rejected the order".

use glitch_core::Venue;
use glitch_execution::error::ExecutionError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AggregatorError {
    #[error("unknown asset: {0}")]
    UnknownAsset(String),

    #[error("no broker registered for venue: {0}")]
    NoBroker(Venue),

    #[error("no routing entry for asset {asset} on venue hint {venue}")]
    NoRouteForVenueHint { asset: String, venue: Venue },

    #[error("size conversion failed: {0}")]
    SizeConversion(String),

    #[error("reference price unavailable for asset {0}")]
    MissingRefPrice(String),

    #[error("config error: {0}")]
    Config(String),

    #[error(transparent)]
    Execution(#[from] ExecutionError),
}
