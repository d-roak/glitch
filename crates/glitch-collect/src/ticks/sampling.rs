//! Receipt-time sampling for offline queue-imbalance studies.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{
    ArchiveError, VerifiedArchive,
    archive::{Event, scan_archive},
    imbalance::{self, BookSample, HorizonPair, QuoteTiming},
};

/// Base receipt delay from the frozen queue-imbalance probe and #79.
pub const PROBE_DELAY_MS: u64 = 1000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SamplingPlan {
    pub coin: String,
    pub channel: String,
    pub trigger_ms: Vec<u64>,
    pub delay_ms: u64,
    pub horizon_ms: u64,
    pub max_age_ms: u64,
    pub max_gap_ms: u64,
    pub max_clock_skew_ms: u64,
}

impl SamplingPlan {
    fn validate(&self) -> Result<(), ArchiveError> {
        if self.coin.is_empty()
            || !matches!(self.channel.as_str(), "bbo" | "l2Book")
            || !(1..=3601).contains(&self.trigger_ms.len())
            || self
                .trigger_ms
                .windows(2)
                .any(|pair| matches!(pair, [first, second] if second.saturating_sub(*first) < 1000))
            || !(PROBE_DELAY_MS..=300_000).contains(&self.delay_ms)
            || !imbalance::valid_horizon(self.horizon_ms)
            || !(1..=300_000).contains(&self.max_age_ms)
            || !(1..=300_000).contains(&self.max_gap_ms)
            || self.max_clock_skew_ms > self.max_gap_ms
            || self
                .trigger_ms
                .last()
                .is_some_and(|last| last.checked_add(self.delay_ms + self.horizon_ms).is_none())
        {
            return Err(ArchiveError::Invalid(
                "invalid queue-imbalance sampling plan",
            ));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct SampledArchive {
    pub archive: VerifiedArchive,
    pub plan: SamplingPlan,
    pub rows: Vec<SampledTrigger>,
}

#[derive(Debug)]
pub struct SampledTrigger {
    pub trigger_ms: u64,
    pub pair: Option<HorizonPair>,
}

struct Quote {
    receipt_ms: u64,
    monotonic_ns: u64,
    source_ms: u64,
    segment: u64,
    sample: BookSample,
}

struct Sampler<'a> {
    plan: &'a SamplingPlan,
    quotes: Vec<Quote>,
    segment: u64,
    receipt_ms: u64,
    connection: Option<u64>,
}

impl Sampler<'_> {
    fn break_coverage(&mut self, receipt_ms: u64) {
        self.segment += 1;
        while self
            .quotes
            .last()
            .is_some_and(|last| last.receipt_ms == receipt_ms)
        {
            self.quotes.pop();
        }
    }

    fn observe(&mut self, record: Event<'_>) -> Result<(), ArchiveError> {
        if record.received_ms < self.receipt_ms {
            return Err(ArchiveError::Invalid(
                "wall-clock receipt timestamps decreased",
            ));
        }
        self.receipt_ms = record.received_ms;
        if self.connection.replace(record.connection) != Some(record.connection)
            || record.message.is_none()
        {
            self.break_coverage(record.received_ms);
        }
        let Some(message) = record.message.filter(|message| {
            message.channel == self.plan.channel && message.coin.as_ref() == Some(&self.plan.coin)
        }) else {
            return Ok(());
        };
        let source_ms = message
            .source_ms
            .ok_or(ArchiveError::Invalid("book has no source time"))?;
        if self
            .quotes
            .last()
            .is_some_and(|last| last.segment == self.segment && source_ms < last.source_ms)
        {
            self.break_coverage(record.received_ms);
            return Ok(());
        }
        if self.quotes.last().is_some_and(|last| {
            let wall = record.received_ms - last.receipt_ms;
            let monotonic = record.monotonic_ns - last.monotonic_ns;
            source_ms.saturating_sub(last.source_ms) > self.plan.max_gap_ms
                || wall > self.plan.max_gap_ms
                || monotonic > self.plan.max_gap_ms * 1_000_000
                || (wall * 1_000_000).abs_diff(monotonic) > self.plan.max_clock_skew_ms * 1_000_000
        }) {
            self.break_coverage(record.received_ms);
        }

        let sample = BookSample::from_parsed(
            message,
            &self.plan.coin,
            QuoteTiming {
                received_ms: record.received_ms,
                at_ms: record.received_ms,
                max_age_ms: self.plan.max_age_ms,
                segment: Some(self.segment),
            },
        );
        match sample {
            Ok(sample) => self.quotes.push(Quote {
                receipt_ms: record.received_ms,
                monotonic_ns: record.monotonic_ns,
                source_ms,
                segment: self.segment,
                sample,
            }),
            Err(imbalance::Error::Book | imbalance::Error::Quality) => {
                self.break_coverage(record.received_ms);
            }
            Err(_) => {
                return Err(ArchiveError::Invalid(
                    "failed to calculate archive book features",
                ));
            }
        }
        Ok(())
    }

    fn as_of(&self, at_ms: u64) -> Option<&Quote> {
        let index = self
            .quotes
            .partition_point(|quote| quote.receipt_ms <= at_ms);
        let quote = self.quotes.get(index.checked_sub(1)?)?;
        let covered = quote.receipt_ms == at_ms
            || self
                .quotes
                .get(index)
                .is_some_and(|next| next.segment == quote.segment);
        (covered && at_ms - quote.source_ms <= self.plan.max_age_ms).then_some(quote)
    }

    fn pair(&self, trigger_ms: u64) -> Result<Option<HorizonPair>, imbalance::Error> {
        let start_ms = trigger_ms + self.plan.delay_ms;
        let end_ms = start_ms + self.plan.horizon_ms;
        let Some((start, end)) = self.as_of(start_ms).zip(self.as_of(end_ms)) else {
            return Ok(None);
        };
        if start.segment != end.segment {
            return Ok(None);
        }
        HorizonPair::new(
            start.sample.at(start_ms),
            end.sample.at(end_ms),
            self.plan.horizon_ms,
        )
        .map(Some)
    }
}

/// Read the verified capture in archive order. Sampling results are returned
/// only after the verifier has checked every chunk and the summary totals.
pub fn sample_archive(capture: &Path, plan: &SamplingPlan) -> Result<SampledArchive, ArchiveError> {
    plan.validate()?;
    let mut sampler = Sampler {
        plan,
        quotes: Vec::new(),
        segment: 0,
        receipt_ms: 0,
        connection: None,
    };
    // A zero cutoff: sampling only needs the coin declared. Endpoints past the
    // capture end stay visible as missing pairs.
    let coins = [plan.coin.as_str()];
    let archive = scan_archive(capture, Some((&coins, 0)), &mut |event| {
        sampler.observe(event)
    })?;
    let rows = plan
        .trigger_ms
        .iter()
        .map(|&trigger_ms| {
            sampler
                .pair(trigger_ms)
                .map(|pair| SampledTrigger { trigger_ms, pair })
                .map_err(|_| ArchiveError::Invalid("failed to calculate archive midpoint markout"))
        })
        .collect::<Result<_, _>>()?;
    Ok(SampledArchive {
        archive,
        plan: plan.clone(),
        rows,
    })
}
