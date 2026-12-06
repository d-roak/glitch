use crate::Value;
use serde::de::{self, DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use std::collections::HashSet;
use std::fmt;

/// Validates the entire input before Serde schema deserialization, including ignored fields.
pub struct Strict;

impl Strict {
    /// Callers opt into unknown-field rejection with `#[serde(deny_unknown_fields)]`.
    pub fn decode<T: DeserializeOwned>(input: &[u8]) -> serde_json::Result<T> {
        Self::value(input)?;
        serde_json::from_slice(input)
    }

    /// Preserves object order and rejects integers outside i64, unpaired surrogates,
    /// non-finite floats and containers nested more than 128 levels deep.
    pub fn value(input: &[u8]) -> serde_json::Result<Value> {
        parse(serde_json::from_slice(input)?, 0)
    }
}

fn invalid(message: impl fmt::Display) -> serde_json::Error {
    de::Error::custom(message)
}

fn parse(raw: &RawValue, depth: usize) -> serde_json::Result<Value> {
    let text = raw.get();
    match text.as_bytes().first().copied() {
        Some(b'{' | b'[') if depth >= 128 => Err(invalid("JSON nesting exceeds 128 containers")),
        Some(b'{') => {
            serde_json::Deserializer::from_str(text).deserialize_map(ObjectVisitor(depth))
        }
        Some(b'[') => {
            let elements: Vec<&RawValue> = serde_json::from_str(text)?;
            elements
                .into_iter()
                .map(|child| parse(child, depth + 1))
                .collect::<Result<_, _>>()
                .map(Value::Array)
        }
        Some(b'"') => serde_json::from_str(text).map(Value::String),
        Some(b'n') => Ok(Value::Null),
        Some(b't') => Ok(Value::Bool(true)),
        Some(b'f') => Ok(Value::Bool(false)),
        _ if text.contains(['.', 'e', 'E']) => serde_json::from_str(text).map(Value::Float),
        _ => text.parse().map(Value::Integer).map_err(invalid),
    }
}

struct ObjectVisitor(usize);

impl<'de> Visitor<'de> for ObjectVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object with unique keys")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        // Scan small objects directly. Promote once to keep large objects linear.
        const INLINE_KEY_LIMIT: usize = 8;
        let mut keys = None;
        let mut entries: Vec<(String, Value)> = Vec::new();
        while let Some((key, raw)) = map.next_entry::<String, &RawValue>()? {
            if entries.len() == INLINE_KEY_LIMIT {
                keys = Some(
                    entries
                        .iter()
                        .map(|(key, _)| key.clone())
                        .collect::<HashSet<_>>(),
                );
            }
            let duplicate = match &mut keys {
                Some(keys) => !keys.insert(key.clone()),
                None => entries.iter().any(|(seen, _)| seen == &key),
            };
            if duplicate {
                return Err(de::Error::custom(format_args!(
                    "duplicate JSON key {key:?}"
                )));
            }
            let value = parse(raw, self.0 + 1).map_err(de::Error::custom)?;
            entries.push((key, value));
        }
        Ok(Value::Object(entries))
    }
}

/// A finite decimal wire string. Preserves its spelling, scale and signed zero.
/// Numeric limits and arithmetic belong to the consuming schema.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct DecimalString(String);

impl DecimalString {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DecimalString {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        fn digits(text: &str) -> bool {
            !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
        }

        let (mantissa, exponent) = text
            .split_once(['e', 'E'])
            .map_or((text.as_str(), None), |(m, e)| (m, Some(e)));
        let unsigned = mantissa.strip_prefix(['+', '-']).unwrap_or(mantissa);
        let valid_mantissa = unsigned.split_once('.').map_or_else(
            || digits(unsigned),
            |(whole, fraction)| {
                (whole.is_empty() || digits(whole))
                    && (fraction.is_empty() || digits(fraction))
                    && !(whole.is_empty() && fraction.is_empty())
            },
        );
        if valid_mantissa
            && exponent.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
        {
            Ok(Self(text))
        } else {
            Err("expected a finite decimal string")
        }
    }
}

impl From<DecimalString> for Value {
    fn from(decimal: DecimalString) -> Self {
        Self::String(decimal.0)
    }
}
