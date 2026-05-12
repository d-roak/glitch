//! `DurationLiteral` — strategy-graph duration literal. Parses human-friendly
//! strings like `"30s"`, `"5m"`, `"1h"`, `"2d"` into a `std::time::Duration`
//! and serializes back to the canonical form.

use std::fmt;
use std::time::Duration;

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DurationLiteral(pub Duration);

impl DurationLiteral {
    pub fn from_seconds(secs: u64) -> Self {
        Self(Duration::from_secs(secs))
    }

    pub fn as_duration(self) -> Duration {
        self.0
    }

    pub fn as_secs(self) -> u64 {
        self.0.as_secs()
    }
}

impl fmt::Display for DurationLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secs = self.0.as_secs();
        if secs == 0 {
            return write!(f, "0s");
        }
        // Prefer the largest exact unit. `90s` stays as `90s` because it
        // isn't an exact whole-minute multiple; same logic for minutes/hours.
        if secs % 86_400 == 0 {
            write!(f, "{}d", secs / 86_400)
        } else if secs % 3_600 == 0 {
            write!(f, "{}h", secs / 3_600)
        } else if secs % 60 == 0 {
            write!(f, "{}m", secs / 60)
        } else {
            write!(f, "{secs}s")
        }
    }
}

fn parse(input: &str) -> Result<Duration, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("duration is empty".into());
    }
    let (digits, unit) = trimmed.split_at(
        trimmed
            .find(|c: char| !c.is_ascii_digit())
            .ok_or_else(|| format!("duration `{trimmed}` is missing a unit suffix"))?,
    );
    if digits.is_empty() {
        return Err(format!("duration `{trimmed}` is missing a numeric value"));
    }
    let n: u64 = digits
        .parse()
        .map_err(|e| format!("duration `{trimmed}` numeric part: {e}"))?;
    let multiplier: u64 = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        other => return Err(format!("duration `{trimmed}` has unknown unit `{other}`")),
    };
    n.checked_mul(multiplier)
        .map(Duration::from_secs)
        .ok_or_else(|| format!("duration `{trimmed}` overflows"))
}

impl Serialize for DurationLiteral {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for DurationLiteral {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = DurationLiteral;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a duration string like \"30s\", \"5m\", \"1h\", \"2d\"")
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Self::Value, E> {
                parse(s).map(DurationLiteral).map_err(de::Error::custom)
            }
        }
        d.deserialize_str(V)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_units() {
        assert_eq!(parse("30s").unwrap(), Duration::from_secs(30));
        assert_eq!(parse("5m").unwrap(), Duration::from_secs(300));
        assert_eq!(parse("1h").unwrap(), Duration::from_secs(3_600));
        assert_eq!(parse("2d").unwrap(), Duration::from_secs(172_800));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse("").is_err());
        assert!(parse("1y").is_err());
        assert!(parse("abc").is_err());
        assert!(parse("5").is_err());
        assert!(parse("h").is_err());
    }

    #[test]
    fn round_trip_json() {
        let d = DurationLiteral::from_seconds(3_600);
        let s = serde_json::to_string(&d).unwrap();
        assert_eq!(s, "\"1h\"");
        let back: DurationLiteral = serde_json::from_str(&s).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn display_picks_largest_exact_unit() {
        assert_eq!(DurationLiteral::from_seconds(90).to_string(), "90s");
        assert_eq!(DurationLiteral::from_seconds(300).to_string(), "5m");
        assert_eq!(DurationLiteral::from_seconds(3_600).to_string(), "1h");
        assert_eq!(DurationLiteral::from_seconds(86_400).to_string(), "1d");
    }
}
