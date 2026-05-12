//! User-facing asset identity. The aggregator's symbol map is keyed by
//! [`AssetRef::name`]; the [`Universe`] disambiguates routing and risk
//! semantics (leverage only applies to perps, prediction markets carry
//! outcome metadata at a higher layer, etc.).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Universe {
    Spot,
    Perp,
    PredictionMarket,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AssetRef {
    pub name: String,
    pub universe: Universe,
}

impl AssetRef {
    pub fn spot(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            universe: Universe::Spot,
        }
    }

    pub fn perp(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            universe: Universe::Perp,
        }
    }

    pub fn prediction(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            universe: Universe::PredictionMarket,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_ref_round_trip_json() {
        let a = AssetRef::spot("BTC");
        let s = serde_json::to_string(&a).unwrap();
        let b: AssetRef = serde_json::from_str(&s).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn universe_serializes_snake_case() {
        let s = serde_json::to_string(&Universe::PredictionMarket).unwrap();
        assert_eq!(s, "\"prediction_market\"");
    }
}
