use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::fmt;
use std::io::{self, Write};

/// The only POST bodies accepted by the collector. No signed actions are representable.
#[derive(Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum InfoRequest<'a> {
    Meta {
        #[serde(skip_serializing_if = "Option::is_none")]
        dex: Option<&'a str>,
    },
    SpotMeta,
    CandleSnapshot {
        req: CandleWindow<'a>,
    },
    FundingHistory {
        coin: &'a str,
        start_time: u64,
        end_time: u64,
    },
    Portfolio {
        user: &'a str,
    },
    ClearinghouseState {
        user: &'a str,
    },
    UserFunding {
        user: &'a str,
        start_time: u64,
        end_time: u64,
    },
    UserFillsByTime {
        user: &'a str,
        start_time: u64,
        end_time: u64,
        aggregate_by_time: bool,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandleWindow<'a> {
    pub coin: &'a str,
    pub interval: &'a str,
    pub start_time: u64,
    pub end_time: u64,
}

impl InfoRequest<'_> {
    pub(crate) fn weight(&self) -> u64 {
        match self {
            Self::ClearinghouseState { .. } => 2,
            Self::Meta { .. } | Self::SpotMeta => 20,
            Self::CandleSnapshot { .. } => 104,
            Self::FundingHistory { .. }
            | Self::Portfolio { .. }
            | Self::UserFunding { .. }
            | Self::UserFillsByTime { .. } => 120,
        }
    }

    pub(crate) fn body(&self) -> Result<Vec<u8>, serde_json::Error> {
        let mut bytes = Vec::new();
        self.serialize(&mut serde_json::Serializer::with_formatter(
            &mut bytes, PythonJson,
        ))?;
        Ok(bytes)
    }
}

// Request shapes contain objects, strings, integers, and booleans. Match
// json.dumps defaults including field order, spaces, and ensure_ascii.
struct PythonJson;
impl serde_json::ser::Formatter for PythonJson {
    fn begin_object_key<W: Write + ?Sized>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }

    fn begin_object_value<W: Write + ?Sized>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }

    fn write_string_fragment<W: Write + ?Sized>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        for unit in fragment.encode_utf16() {
            if unit < 127 {
                writer.write_all(&[unit as u8])?;
            } else {
                write!(writer, "\\u{unit:04x}")?;
            }
        }
        Ok(())
    }
}

struct StrictValue(Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(StrictVisitor).map(Self)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON without duplicate keys")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut object = Map::new();
        while let Some((key, StrictValue(value))) = map.next_entry::<String, StrictValue>()? {
            if object.insert(key, value).is_some() {
                return Err(serde::de::Error::custom("duplicate public JSON key"));
            }
        }
        Ok(Value::Object(object))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(StrictValue(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    #[allow(clippy::disallowed_types)]
    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(value)
            .map(Value::Number)
            .ok_or_else(|| E::custom("nonfinite public JSON number"))
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice::<StrictValue>(bytes).map(|strict| strict.0)
}

#[cfg(test)]
#[path = "wire_test.rs"]
mod tests;
