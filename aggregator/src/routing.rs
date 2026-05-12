//! Routing policy + venue selection. Phase 2 ships one policy:
//! "prefer the configured venue, fall back through the list" with an
//! optional caller-supplied `venue_hint` that takes precedence.

use glitch_core::Venue;

use crate::error::AggregatorError;
use crate::symbol_map::{AssetEntry, VenueRouting};

/// Single-venue routing policy. Cross-venue smart routing is explicitly
/// out of scope for Phase 2 (see [`docs/architecture/aggregators.md`]).
#[derive(Debug, Clone, Default)]
pub struct RoutingPolicy {
    /// Optional preference list. When set, the aggregator scans this list
    /// in order and picks the first venue with a routing entry for the
    /// asset. Falls back to the asset's listed routings if no preferred
    /// venue matches.
    pub preferred_venues: Vec<Venue>,
}

impl RoutingPolicy {
    pub fn prefer(venues: impl IntoIterator<Item = Venue>) -> Self {
        Self {
            preferred_venues: venues.into_iter().collect(),
        }
    }

    /// Pick the venue + routing entry for an asset, honouring an optional
    /// hint that overrides the policy.
    pub fn select<'a>(
        &self,
        entry: &'a AssetEntry,
        hint: Option<Venue>,
    ) -> Result<&'a VenueRouting, AggregatorError> {
        if let Some(venue) = hint {
            return entry.routing.iter().find(|r| r.venue == venue).ok_or(
                AggregatorError::NoRouteForVenueHint {
                    asset: entry.name.clone(),
                    venue,
                },
            );
        }

        for preferred in &self.preferred_venues {
            if let Some(r) = entry.routing.iter().find(|r| r.venue == *preferred) {
                return Ok(r);
            }
        }

        entry
            .routing
            .first()
            .ok_or_else(|| AggregatorError::UnknownAsset(entry.name.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::Universe;
    use crate::symbol_map::VenueRouting;

    fn entry(name: &str, routings: Vec<(Venue, &str)>) -> AssetEntry {
        AssetEntry {
            name: name.to_string(),
            universe: Universe::Spot,
            routing: routings
                .into_iter()
                .map(|(v, s)| VenueRouting {
                    venue: v,
                    symbol: s.to_string(),
                    match_base: None,
                    tick_size: None,
                    lot_size: None,
                    min_qty: None,
                })
                .collect(),
        }
    }

    #[test]
    fn picks_first_when_no_policy() {
        let e = entry(
            "BTC",
            vec![(Venue::Binance, "btcusdt"), (Venue::Polymarket, "1")],
        );
        let p = RoutingPolicy::default();
        let r = p.select(&e, None).unwrap();
        assert_eq!(r.venue, Venue::Binance);
    }

    #[test]
    fn policy_overrides_listing_order() {
        let e = entry(
            "BTC",
            vec![(Venue::Binance, "btcusdt"), (Venue::Polymarket, "1")],
        );
        let p = RoutingPolicy::prefer([Venue::Polymarket, Venue::Binance]);
        let r = p.select(&e, None).unwrap();
        assert_eq!(r.venue, Venue::Polymarket);
    }

    #[test]
    fn hint_beats_policy() {
        let e = entry(
            "BTC",
            vec![(Venue::Binance, "btcusdt"), (Venue::Polymarket, "1")],
        );
        let p = RoutingPolicy::prefer([Venue::Binance]);
        let r = p.select(&e, Some(Venue::Polymarket)).unwrap();
        assert_eq!(r.venue, Venue::Polymarket);
    }

    #[test]
    fn hint_without_route_errors() {
        let e = entry("BTC", vec![(Venue::Binance, "btcusdt")]);
        let p = RoutingPolicy::default();
        let err = p.select(&e, Some(Venue::Polymarket)).unwrap_err();
        assert!(matches!(err, AggregatorError::NoRouteForVenueHint { .. }));
    }
}
