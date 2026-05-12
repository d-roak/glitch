//! `AggregatedEvent` — a `MarketEvent` re-tagged with the user-facing
//! asset name and the venue that produced it. Strategy engines subscribe
//! per asset (`"BTC"`) and never see the venue's native symbol.

use glitch_core::{MarketEvent, Venue};
use serde::{Deserialize, Serialize};

use crate::asset::Universe;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AggregatedEvent {
    pub asset: String,
    pub universe: Universe,
    pub venue_used: Venue,
    pub inner: MarketEvent,
}

impl AggregatedEvent {
    pub fn new(
        asset: impl Into<String>,
        universe: Universe,
        venue_used: Venue,
        inner: MarketEvent,
    ) -> Self {
        Self {
            asset: asset.into(),
            universe,
            venue_used,
            inner,
        }
    }
}
