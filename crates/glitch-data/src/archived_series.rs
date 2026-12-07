//! Validation and point-in-time reads for versioned archived series.

use std::{collections::BTreeSet, iter::Peekable, slice};

use bigdecimal::BigDecimal;
use serde::{Deserialize, Serialize};

const MAX_UTC_MS: u64 = 253_402_300_799_999; // End of year 9999.
const MIN_BASELINE_RETURNS: u64 = 20;
const DECIMAL_DIGITS: usize = 24;
const RETURN_SCALE: i64 = 24;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Delisted,
    Rugged,
    Disappeared,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    MalformedArchive,
    UnsupportedVersion,
    InvalidCensus,
    InvalidSeriesPolicy,
    TimestampOrder,
    InvalidTimestamp,
    InvalidPublicationTime,
    Gap,
    InvalidPrice,
    InvalidVolume,
    InvalidEvent,
    UnexplainedPriceJump,
}

#[derive(Debug, Serialize)]
pub struct Quarantine {
    pub source_sha256: String,
    pub reason: Reason,
    pub instrument: Option<String>,
    /// Zero-based row index, when the failure is tied to an observation.
    pub row: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub observed_at_utc_ms: u64,
    pub public_at_utc_ms: u64,
    pub price: String,
    pub volume: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EventKind {
    Split,
    Dividend,
    Listing,
    Funding,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    #[serde(rename = "kind")]
    _kind: EventKind,
    effective_at_utc_ms: u64,
    public_at_utc_ms: u64,
    price_factor: String,
    source: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    instrument: String,
    status: Status,
    listed_public_at_utc_ms: u64,
    status_public_at_utc_ms: u64,
    max_gap_ms: u64,
    max_volume: String,
    rows: Vec<Observation>,
    events: Vec<Event>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    schema_version: u32,
    census_source: String,
    census: Vec<String>,
    series: Vec<Series>,
}

#[derive(Debug)]
pub struct ValidatedArchive {
    source_sha256: String,
    series: Vec<Series>,
}

#[derive(Debug)]
pub struct SeriesSnapshot<'a> {
    pub instrument: &'a str,
    pub status: Status,
    pub rows: &'a [Observation],
}

impl ValidatedArchive {
    /// Validate the complete file before making any observations available.
    pub fn from_json(bytes: &[u8]) -> Result<Self, Quarantine> {
        let source_sha256 = glitch_canon::sha256_hex(bytes);
        let quarantine = |reason, instrument, row| Quarantine {
            source_sha256: source_sha256.clone(),
            reason,
            instrument,
            row,
        };
        let archive: Archive = serde_json::from_slice(bytes)
            .map_err(|_| quarantine(Reason::MalformedArchive, None, None))?;
        if archive.schema_version != 1 {
            return Err(quarantine(Reason::UnsupportedVersion, None, None));
        }
        let mut missing = BTreeSet::new();
        if archive.census_source.trim().is_empty()
            || archive.census.is_empty()
            || archive.census.iter().any(|instrument| {
                instrument.trim().is_empty() || !missing.insert(instrument.as_str())
            })
        {
            return Err(quarantine(Reason::InvalidCensus, None, None));
        }
        for series in &archive.series {
            if !missing.remove(series.instrument.as_str()) {
                return Err(quarantine(
                    Reason::InvalidCensus,
                    Some(series.instrument.clone()),
                    None,
                ));
            }
            series.validate().map_err(|(reason, row)| {
                quarantine(reason, Some(series.instrument.clone()), row)
            })?;
        }
        if let Some(instrument) = missing.first() {
            return Err(quarantine(
                Reason::InvalidCensus,
                Some((*instrument).into()),
                None,
            ));
        }
        Ok(Self {
            source_sha256,
            series: archive.series,
        })
    }

    pub fn source_sha256(&self) -> &str {
        &self.source_sha256
    }

    /// The census count includes terminal instruments and those without observations.
    pub fn instrument_count(&self) -> usize {
        self.series.len()
    }

    pub fn as_of(&self, decision_utc_ms: u64) -> Vec<SeriesSnapshot<'_>> {
        self.series
            .iter()
            .filter(|series| series.listed_public_at_utc_ms <= decision_utc_ms)
            .map(|series| {
                let (rows, _) = series.rows.split_at(
                    series
                        .rows
                        .partition_point(|row| row.public_at_utc_ms <= decision_utc_ms),
                );
                SeriesSnapshot {
                    instrument: &series.instrument,
                    status: if series.status_public_at_utc_ms <= decision_utc_ms {
                        series.status
                    } else {
                        Status::Active
                    },
                    rows,
                }
            })
            .collect()
    }
}

fn decimal(text: &str) -> Option<BigDecimal> {
    let magnitude = text.strip_prefix('-').unwrap_or(text);
    let (whole, fractional) = magnitude.split_once('.').unwrap_or((magnitude, ""));
    if whole.is_empty()
        || whole.len() > DECIMAL_DIGITS
        || fractional.len() > DECIMAL_DIGITS
        || magnitude.ends_with('.')
        || !whole
            .bytes()
            .chain(fractional.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    text.parse().ok()
}

fn positive_decimal(text: &str) -> Option<BigDecimal> {
    decimal(text).filter(|number| *number > 0)
}

impl Series {
    fn validate(&self) -> Result<(), (Reason, Option<usize>)> {
        let active = self.status == Status::Active;
        if self.instrument.trim().is_empty()
            || self.listed_public_at_utc_ms > MAX_UTC_MS
            || self.status_public_at_utc_ms > MAX_UTC_MS
            || (active
                && (self.rows.is_empty()
                    || self.status_public_at_utc_ms != self.listed_public_at_utc_ms))
            || (!active && self.status_public_at_utc_ms <= self.listed_public_at_utc_ms)
        {
            return Err((Reason::InvalidCensus, None));
        }
        let max_volume = decimal(&self.max_volume)
            .filter(|number| *number >= 0)
            .ok_or((Reason::InvalidSeriesPolicy, None))?;
        if !(1..=MAX_UTC_MS).contains(&self.max_gap_ms) {
            return Err((Reason::InvalidSeriesPolicy, None));
        }
        let mut previous_effective = None;
        for event in &self.events {
            if event.source.trim().is_empty()
                || event.effective_at_utc_ms > MAX_UTC_MS
                || event.public_at_utc_ms > MAX_UTC_MS
                || previous_effective.is_some_and(|time| time > event.effective_at_utc_ms)
                || positive_decimal(&event.price_factor).is_none()
            {
                return Err((Reason::InvalidEvent, None));
            }
            previous_effective = Some(event.effective_at_utc_ms);
        }
        let mut events = self.events.iter().peekable();
        let mut previous = None;
        let mut baseline = Baseline::default();
        for (index, row) in self.rows.iter().enumerate() {
            let at_row = |reason| (reason, Some(index));
            let price = self.validate_row(row, &max_volume).map_err(at_row)?;
            let previous_price = previous.replace((row, price.clone()));
            if let Some((prior, prior_price)) = previous_price {
                let gap = row
                    .observed_at_utc_ms
                    .checked_sub(prior.observed_at_utc_ms)
                    .filter(|gap| *gap > 0)
                    .ok_or_else(|| at_row(Reason::TimestampOrder))?;
                if gap > self.max_gap_ms {
                    return Err(at_row(Reason::Gap));
                }
                if row.public_at_utc_ms < prior.public_at_utc_ms {
                    return Err(at_row(Reason::InvalidPublicationTime));
                }
                let change =
                    interval_return(&mut events, prior, row, &prior_price, &price, &baseline)
                        .ok_or_else(|| at_row(Reason::UnexplainedPriceJump))?;
                baseline.add(&change);
            }
        }
        Ok(())
    }

    fn validate_row(
        &self,
        row: &Observation,
        max_volume: &BigDecimal,
    ) -> Result<BigDecimal, Reason> {
        if row.observed_at_utc_ms > MAX_UTC_MS {
            return Err(Reason::InvalidTimestamp);
        }
        if row.public_at_utc_ms < row.observed_at_utc_ms.max(self.listed_public_at_utc_ms)
            || row.public_at_utc_ms > MAX_UTC_MS
        {
            return Err(Reason::InvalidPublicationTime);
        }
        decimal(&row.volume)
            .filter(|volume| *volume >= 0 && volume <= max_volume)
            .ok_or(Reason::InvalidVolume)?;
        positive_decimal(&row.price).ok_or(Reason::InvalidPrice)
    }
}

fn interval_return(
    events: &mut Peekable<slice::Iter<'_, Event>>,
    prior: &Observation,
    row: &Observation,
    prior_price: &BigDecimal,
    price: &BigDecimal,
    baseline: &Baseline,
) -> Option<BigDecimal> {
    let raw_change = relative_return(prior_price, price);
    let mut adjustment = None;
    while let Some(event) =
        events.next_if(|event| event.effective_at_utc_ms <= row.observed_at_utc_ms)
    {
        if adjustment.is_none()
            && baseline.ready()
            && event.effective_at_utc_ms > prior.observed_at_utc_ms
            && event.public_at_utc_ms <= row.public_at_utc_ms
            && let Some(factor) = positive_decimal(&event.price_factor)
        {
            let adjusted = relative_return(&(prior_price * factor), price);
            if !baseline.outlier(&adjusted) {
                adjustment = Some(adjusted);
            }
        }
    }
    adjustment.or_else(|| (!baseline.outlier(&raw_change)).then_some(raw_change))
}

fn relative_return(prior: &BigDecimal, price: &BigDecimal) -> BigDecimal {
    // A price multiplied by an event factor can have up to 48 fractional digits.
    const INPUT_SCALE: i64 = 2 * DECIMAL_DIGITS as i64;
    let (numerator, _) = (price - prior)
        .with_scale(INPUT_SCALE + RETURN_SCALE)
        .into_bigint_and_scale();
    let (denominator, _) = prior.with_scale(INPUT_SCALE).into_bigint_and_scale();
    BigDecimal::new(numerator / denominator, RETURN_SCALE)
}

#[derive(Default)]
struct Baseline {
    count: u64,
    sum: BigDecimal,
    sum_of_squares: BigDecimal,
}

impl Baseline {
    fn ready(&self) -> bool {
        self.count >= MIN_BASELINE_RETURNS
    }

    fn outlier(&self, change: &BigDecimal) -> bool {
        if !self.ready() {
            return false;
        }
        // Compare squared distance with 100 times population variance.
        // Multiply both sides by count² to avoid rounding a mean or computing a root.
        let count = BigDecimal::from(self.count);
        let distance = change * &count - &self.sum;
        let variance = &count * &self.sum_of_squares - &self.sum * &self.sum;
        &distance * &distance > variance * BigDecimal::from(100)
    }

    fn add(&mut self, change: &BigDecimal) {
        self.count += 1;
        self.sum += change;
        self.sum_of_squares += change * change;
    }
}
