//! Symbol map — versioned table that pairs a user-facing asset name with
//! one or more venue-specific identifiers. Loaded from
//! `config/symbols.toml`. Routing entries are ordered: the first entry is
//! the preferred venue for that asset.

use std::collections::HashMap;
use std::path::Path;

use glitch_core::Venue;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::asset::{AssetRef, Universe};
use crate::error::AggregatorError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VenueRouting {
    pub venue: Venue,
    /// Venue-native identifier handed to the data connector and used as
    /// `OrderRequest::token_id` when placing orders.
    pub symbol: String,
    /// What the incoming `MarketEvent.symbol().base` will look like for
    /// this routing. Binance normalises `"btcusdt"` → `Symbol { base: "BTC",
    /// quote: "USDT" }`, so we need a separate match key. Defaults to
    /// `symbol` when unset (matches Polymarket, where the asset_id is
    /// preserved as `Symbol.base`).
    #[serde(default)]
    pub match_base: Option<String>,
    #[serde(default)]
    pub tick_size: Option<Decimal>,
    #[serde(default)]
    pub lot_size: Option<Decimal>,
    #[serde(default)]
    pub min_qty: Option<Decimal>,
}

impl VenueRouting {
    /// Identifier used to recognise events coming back from this venue.
    pub fn match_key(&self) -> &str {
        self.match_base.as_deref().unwrap_or(&self.symbol)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetEntry {
    pub name: String,
    pub universe: Universe,
    #[serde(default)]
    pub routing: Vec<VenueRouting>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SymbolMapFile {
    #[serde(default, rename = "asset")]
    assets: Vec<AssetEntry>,
}

/// Forward lookups by user-facing asset name; reverse lookups go from
/// `(venue, venue_symbol)` back to the asset name (used by the rename
/// loop in [`crate::Aggregator`]).
#[derive(Debug, Clone, Default)]
pub struct SymbolMap {
    by_name: HashMap<String, AssetEntry>,
    reverse: HashMap<(Venue, String), String>,
}

impl SymbolMap {
    /// Build a map from explicit entries. Useful for tests.
    pub fn from_entries(entries: Vec<AssetEntry>) -> Self {
        let mut by_name = HashMap::with_capacity(entries.len());
        let mut reverse = HashMap::new();
        for entry in entries {
            for r in &entry.routing {
                reverse.insert((r.venue, r.match_key().to_string()), entry.name.clone());
            }
            by_name.insert(entry.name.clone(), entry);
        }
        Self { by_name, reverse }
    }

    /// Load from a TOML file. The expected shape is:
    ///
    /// ```toml
    /// [[asset]]
    /// name = "BTC"
    /// universe = "spot"
    /// [[asset.routing]]
    /// venue = "binance"
    /// symbol = "btcusdt"
    /// ```
    pub fn load(path: &Path) -> Result<Self, AggregatorError> {
        let body = std::fs::read_to_string(path)
            .map_err(|e| AggregatorError::Config(format!("reading {}: {e}", path.display())))?;
        Self::parse(&body)
    }

    pub fn parse(body: &str) -> Result<Self, AggregatorError> {
        let parsed: SymbolMapFile = toml::from_str(body)
            .map_err(|e| AggregatorError::Config(format!("parsing symbols.toml: {e}")))?;
        Ok(Self::from_entries(parsed.assets))
    }

    pub fn lookup(&self, name: &str) -> Option<&AssetEntry> {
        self.by_name.get(name)
    }

    /// Resolve `(venue, venue_symbol)` back to the user-facing asset name.
    pub fn asset_for(&self, venue: Venue, symbol: &str) -> Option<&str> {
        self.reverse
            .get(&(venue, symbol.to_string()))
            .map(String::as_str)
    }

    /// Asset-ref helper — pairs name with universe.
    pub fn asset_ref(&self, name: &str) -> Option<AssetRef> {
        self.by_name.get(name).map(|e| AssetRef {
            name: e.name.clone(),
            universe: e.universe,
        })
    }

    /// All venues that have at least one routing entry.
    pub fn venues(&self) -> impl Iterator<Item = Venue> + '_ {
        let mut seen = std::collections::HashSet::new();
        self.by_name
            .values()
            .flat_map(|e| e.routing.iter())
            .map(|r| r.venue)
            .filter(move |v| seen.insert(*v))
    }

    /// Every venue symbol mapped to `venue` across all assets.
    pub fn symbols_for_venue(&self, venue: Venue) -> Vec<String> {
        self.by_name
            .values()
            .flat_map(|e| e.routing.iter())
            .filter(|r| r.venue == venue)
            .map(|r| r.symbol.clone())
            .collect()
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[[asset]]
name = "BTC"
universe = "spot"

[[asset.routing]]
venue = "binance"
symbol = "btcusdt"
match_base = "BTC"
tick_size = "0.01"
lot_size = "0.00001"

[[asset.routing]]
venue = "polymarket"
symbol = "12345"

[[asset]]
name = "ETH"
universe = "spot"

[[asset.routing]]
venue = "binance"
symbol = "ethusdt"
match_base = "ETH"
"#;

    #[test]
    fn parses_sample() {
        let map = SymbolMap::parse(SAMPLE).unwrap();
        assert_eq!(map.len(), 2);
        let btc = map.lookup("BTC").unwrap();
        assert_eq!(btc.routing.len(), 2);
        assert_eq!(btc.routing[0].venue, Venue::Binance);
        assert_eq!(btc.routing[0].symbol, "btcusdt");
    }

    #[test]
    fn reverse_lookup_uses_match_base() {
        let map = SymbolMap::parse(SAMPLE).unwrap();
        // Binance normalises btcusdt → Symbol { base: "BTC" }; we match on "BTC".
        assert_eq!(map.asset_for(Venue::Binance, "BTC"), Some("BTC"));
        assert_eq!(map.asset_for(Venue::Binance, "ETH"), Some("ETH"));
        // Polymarket: match_base unset, so the venue symbol is the match key.
        assert_eq!(map.asset_for(Venue::Polymarket, "12345"), Some("BTC"));
        assert_eq!(map.asset_for(Venue::Polymarket, "missing"), None);
    }

    #[test]
    fn symbols_for_venue_aggregates() {
        let map = SymbolMap::parse(SAMPLE).unwrap();
        let mut binance = map.symbols_for_venue(Venue::Binance);
        binance.sort();
        assert_eq!(binance, vec!["btcusdt", "ethusdt"]);
    }

    #[test]
    fn unknown_universe_rejected() {
        let bad = r#"
[[asset]]
name = "X"
universe = "weird"
"#;
        assert!(SymbolMap::parse(bad).is_err());
    }
}
