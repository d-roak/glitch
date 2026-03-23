use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

// --- Gamma API types ---

/// Gamma API event — we only extract fields we use and ignore the rest.
/// All fields are optional/defaulted because the API shape is loose.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GammaEvent {
    #[serde(deserialize_with = "string_or_number")]
    pub id: String,
    pub slug: String,
    pub title: String,
    pub active: bool,
    pub closed: bool,
    pub markets: Vec<GammaMarket>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GammaMarket {
    #[serde(deserialize_with = "string_or_number")]
    pub id: String,
    pub question: String,
    pub condition_id: String,
    pub slug: String,
    pub active: bool,
    pub closed: bool,
    #[serde(deserialize_with = "json_string_array")]
    pub clob_token_ids: Vec<String>,
    #[serde(deserialize_with = "json_string_array")]
    pub outcomes: Vec<String>,
    pub minimum_tick_size: Option<String>,
    pub enable_order_book: bool,
    pub neg_risk: bool,
}

/// Deserialize a value that might be a string or a number into a String.
fn string_or_number<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de;

    struct StringOrNumber;

    impl<'de> de::Visitor<'de> for StringOrNumber {
        type Value = String;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("string or number")
        }

        fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
            Ok(v.to_string())
        }

        fn visit_string<E: de::Error>(self, v: String) -> Result<String, E> {
            Ok(v)
        }

        fn visit_u64<E: de::Error>(self, v: u64) -> Result<String, E> {
            Ok(v.to_string())
        }

        fn visit_i64<E: de::Error>(self, v: i64) -> Result<String, E> {
            Ok(v.to_string())
        }

        fn visit_f64<E: de::Error>(self, v: f64) -> Result<String, E> {
            Ok(v.to_string())
        }
    }

    deserializer.deserialize_any(StringOrNumber)
}

/// Deserialize a field that can be either a JSON array or a JSON-encoded string
/// containing an array (e.g. `"[\"a\", \"b\"]"` or `["a", "b"]`).
fn json_string_array<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de;

    struct ArrayOrString;

    impl<'de> de::Visitor<'de> for ArrayOrString {
        type Value = Vec<String>;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("array or JSON-encoded string array")
        }

        fn visit_str<E: de::Error>(self, v: &str) -> Result<Vec<String>, E> {
            serde_json::from_str(v).map_err(de::Error::custom)
        }

        fn visit_string<E: de::Error>(self, v: String) -> Result<Vec<String>, E> {
            serde_json::from_str(&v).map_err(de::Error::custom)
        }

        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<String>, A::Error> {
            let mut v = Vec::new();
            while let Some(item) = seq.next_element::<String>()? {
                v.push(item);
            }
            Ok(v)
        }

        fn visit_none<E: de::Error>(self) -> Result<Vec<String>, E> {
            Ok(Vec::new())
        }

        fn visit_unit<E: de::Error>(self) -> Result<Vec<String>, E> {
            Ok(Vec::new())
        }
    }

    deserializer.deserialize_any(ArrayOrString)
}

// --- CLOB API types ---

#[derive(Debug, Clone, Deserialize)]
pub struct OrderbookSnapshot {
    pub bids: Vec<OrderbookLevel>,
    pub asks: Vec<OrderbookLevel>,
    #[serde(default)]
    pub tick_size: Option<String>,
    #[serde(default)]
    pub min_order_size: Option<String>,
    #[serde(default)]
    pub neg_risk: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct OrderbookLevel {
    pub price: String,
    pub size: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MidpointResponse {
    pub mid: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpreadResponse {
    pub spread: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PriceResponse {
    pub price: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LastTradeResponse {
    pub price: String,
    #[serde(default)]
    pub side: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PriceHistoryPoint {
    pub t: i64,
    pub p: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceHistoryInterval {
    OneHour,
    SixHours,
    OneDay,
    OneWeek,
    OneMonth,
    Max,
}

impl PriceHistoryInterval {
    pub fn as_str(&self) -> &str {
        match self {
            Self::OneHour => "1h",
            Self::SixHours => "6h",
            Self::OneDay => "1d",
            Self::OneWeek => "1w",
            Self::OneMonth => "1m",
            Self::Max => "max",
        }
    }
}

// --- Query parameters ---

#[derive(Debug, Default)]
pub struct EventQuery {
    pub active: Option<bool>,
    pub closed: Option<bool>,
    pub slug: Option<String>,
    pub tag_id: Option<String>,
    pub order: Option<String>,
    pub ascending: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}
