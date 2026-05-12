//! `glitch-aggregator` — symbol normalization, lazy data fan-out, and
//! single-venue order routing between `glitch-data-*` connectors and the
//! strategy engine. See [`docs/architecture/aggregators.md`].
//!
//! Public surface:
//! - [`AssetRef`], [`Universe`] — user-facing asset identity.
//! - [`AggregatedEvent`] — `MarketEvent` re-tagged with the asset name and
//!   the venue it came from.
//! - [`SymbolMap`], [`VenueRouting`] — venue-symbol resolution loaded from
//!   `config/symbols.toml`.
//! - [`Aggregator`] — entry point; subscribes to data and routes intents.
//! - [`AggregatorError`] — fallible operations on the aggregator.
//!
//! `OrderIntent` and `SizeSpec` come from `glitch-risk` and are re-exported
//! here for engine consumers.

pub mod asset;
pub mod error;
pub mod event;
pub mod routing;
pub mod symbol_map;

mod aggregator;

pub use aggregator::{static_ref_prices, Aggregator, BrokerMap, RefPriceFn};
pub use asset::{AssetRef, Universe};
pub use error::AggregatorError;
pub use event::AggregatedEvent;
pub use routing::RoutingPolicy;
pub use symbol_map::{SymbolMap, VenueRouting};

pub use glitch_risk::{IntentKind, OrderIntent, SizeSpec, Tif};
