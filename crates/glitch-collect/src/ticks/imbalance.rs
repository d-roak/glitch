//! Offline top-of-book features and a finite-horizon conditional mean.

use std::collections::BTreeMap;

use glitch_data::tick::schema::{self, ParsedMessage, parse_message};
use glitch_num::{Dec, NumError, py_context::PyContext};
use serde_json::Value;

mod logistic;
pub use logistic::{
    ArchiveReport, EvaluationError, FoldReport, FoldScores, GuardedArchiveReport, LogisticPlan,
    PermutationOutcome, ThresholdControlScores, evaluate_archive,
    evaluate_archive_with_permutation, walk_forward,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Frame(#[from] schema::Error),
    #[error(transparent)]
    Decimal(#[from] NumError),
    #[error("expected a complete, unlocked and uncrossed BBO or fast L2 book")]
    Book,
    #[error("quote is stale, out of time order or outside continuous coverage")]
    Quality,
    #[error("label must use the declared horizon, asset, channel and continuous segment")]
    Pair,
    #[error("invalid bin edges or horizon")]
    Config,
    #[error("sample belongs to a different study or violates its time boundary")]
    Study,
}

/// Times share the capture wall-clock domain. The caller must assign distinct
/// continuous segments across gaps and pass None for uncovered instants.
#[derive(Clone, Copy, Debug)]
pub struct QuoteTiming {
    pub received_ms: u64,
    pub at_ms: u64,
    pub max_age_ms: u64,
    pub segment: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct BookSample {
    coin: String,
    channel: String,
    at_ms: u64,
    segment: u64,
    mid: Dec,
    spread: Dec,
    imbalance: Dec,
    weighted_mid: Dec,
}

fn level_decimal(level: &Value, field: &str) -> Result<Dec, Error> {
    let text = level
        .get(field)
        .and_then(Value::as_str)
        .ok_or(Error::Book)?;
    Ok(Dec::parse(&text.trim().replace('_', ""))?)
}

impl BookSample {
    /// Apply the capture schema, then qualify the quote at the sampling instant.
    pub fn from_frame(raw: &str, coin: &str, timing: QuoteTiming) -> Result<Self, Error> {
        Self::from_parsed(parse_message(raw, &[coin])?, coin, timing)
    }

    pub(super) fn from_parsed(
        parsed: ParsedMessage,
        coin: &str,
        timing: QuoteTiming,
    ) -> Result<Self, Error> {
        let source_ms = parsed.source_ms.ok_or(Error::Book)?;
        let segment = timing.segment.ok_or(Error::Quality)?;
        if source_ms > timing.received_ms
            || timing.received_ms > timing.at_ms
            || timing.at_ms - source_ms > timing.max_age_ms
        {
            return Err(Error::Quality);
        }
        let data = parsed.payload.get("data").ok_or(Error::Book)?;
        let (bid, ask) = match parsed.channel.as_str() {
            "bbo" => {
                let bbo = data.get("bbo").ok_or(Error::Book)?;
                (bbo.get(0), bbo.get(1))
            }
            "l2Book" if data.get("fast").and_then(Value::as_bool) == Some(true) => {
                let levels = data.get("levels").ok_or(Error::Book)?;
                (
                    levels.get(0).and_then(|side| side.get(0)),
                    levels.get(1).and_then(|side| side.get(0)),
                )
            }
            _ => return Err(Error::Book),
        };
        let bid = bid.ok_or(Error::Book)?;
        let ask = ask.ok_or(Error::Book)?;
        let bid_price = level_decimal(bid, "px")?;
        let ask_price = level_decimal(ask, "px")?;
        if !bid_price.compare(&ask_price).is_lt() {
            return Err(Error::Book);
        }
        let bid_size = level_decimal(bid, "sz")?;
        let ask_size = level_decimal(ask, "sz")?;
        let ctx = PyContext::default28();
        let size = bid_size.checked_add(&ask_size)?;
        let numerator = ctx
            .mul(&bid_size, &ask_price)?
            .checked_add(&ctx.mul(&ask_size, &bid_price)?)?;
        Ok(Self {
            coin: coin.to_owned(),
            channel: parsed.channel,
            at_ms: timing.at_ms,
            segment,
            mid: ctx.div(&bid_price.checked_add(&ask_price)?, &Dec::parse("2")?)?,
            spread: ask_price.checked_sub(&bid_price)?,
            imbalance: ctx.div(&bid_size.checked_sub(&ask_size)?, &size)?,
            weighted_mid: ctx.div(&numerator, &size)?,
        })
    }

    pub(super) fn at(&self, at_ms: u64) -> Self {
        Self {
            at_ms,
            ..self.clone()
        }
    }

    pub fn mid(&self) -> Dec {
        self.mid
    }
    pub fn spread(&self) -> Dec {
        self.spread
    }
    pub fn imbalance(&self) -> Dec {
        self.imbalance
    }
    pub fn weighted_mid(&self) -> Dec {
        self.weighted_mid
    }
}

#[derive(Debug)]
pub struct HorizonPair {
    start: BookSample,
    end_ms: u64,
    horizon_ms: u64,
    change: Dec,
}

pub(super) fn valid_horizon(ms: u64) -> bool {
    (30_000..=300_000).contains(&ms)
}

impl HorizonPair {
    pub fn start(&self) -> &BookSample {
        &self.start
    }

    pub fn end_ms(&self) -> u64 {
        self.end_ms
    }

    pub fn change(&self) -> Dec {
        self.change
    }

    /// Use as-of quotes at the start and end instants in a single capture.
    pub fn new(start: BookSample, end: BookSample, horizon_ms: u64) -> Result<Self, Error> {
        if !valid_horizon(horizon_ms)
            || end.at_ms.checked_sub(start.at_ms) != Some(horizon_ms)
            || start.coin != end.coin
            || start.channel != end.channel
            || start.segment != end.segment
        {
            return Err(Error::Pair);
        }
        Ok(Self {
            change: end.mid.checked_sub(&start.mid)?,
            start,
            end_ms: end.at_ms,
            horizon_ms,
        })
    }
}

pub struct BinnedMicroprice {
    coin: String,
    channel: String,
    cutoff_ms: u64,
    imbalance_edges: Vec<Dec>,
    spread_edges: Vec<Dec>,
    bins: BTreeMap<(usize, usize), (Dec, u64)>,
}

#[derive(Debug)]
pub struct Estimate {
    pub observations: u64,
    pub adjustment: Dec,
    pub microprice: Dec,
}

impl BinnedMicroprice {
    /// Use only labels ending strictly before cutoff_ms. Pairs must be ordered
    /// by distinct start times. Edges are lower bounds for the next bin.
    pub fn fit(
        coin: &str,
        channel: &str,
        horizon_ms: u64,
        imbalance_edges: Vec<Dec>,
        spread_edges: Vec<Dec>,
        cutoff_ms: u64,
        pairs: &[HorizonPair],
    ) -> Result<Self, Error> {
        let min = Dec::parse("-1")?;
        let max = Dec::parse("1")?;
        let zero = Dec::parse("0")?;
        if coin.is_empty()
            || !matches!(channel, "bbo" | "l2Book")
            || !valid_horizon(horizon_ms)
            || [&imbalance_edges, &spread_edges].iter().any(|edges| {
                edges
                    .iter()
                    .zip(edges.iter().skip(1))
                    .any(|(a, b)| !a.compare(b).is_lt())
            })
            || imbalance_edges
                .iter()
                .any(|edge| !min.compare(edge).is_lt() || !edge.compare(&max).is_lt())
            || spread_edges.iter().any(|edge| !zero.compare(edge).is_lt())
        {
            return Err(Error::Config);
        }
        let mut model = Self {
            coin: coin.to_owned(),
            channel: channel.to_owned(),
            cutoff_ms,
            imbalance_edges,
            spread_edges,
            bins: BTreeMap::new(),
        };
        let mut previous = None;
        for pair in pairs {
            if !model.matches(&pair.start)
                || pair.horizon_ms != horizon_ms
                || previous.is_some_and(|at| at >= pair.start.at_ms)
            {
                return Err(Error::Study);
            }
            previous = Some(pair.start.at_ms);
            if pair.end_ms < cutoff_ms {
                let key = model.bin(&pair.start);
                let (sum, count) = model.bins.entry(key).or_insert((zero, 0));
                *sum = sum.checked_add(&pair.change)?;
                *count += 1;
            }
        }
        Ok(model)
    }

    pub fn estimate(&self, sample: &BookSample) -> Result<Option<Estimate>, Error> {
        if !self.matches(sample) || sample.at_ms < self.cutoff_ms {
            return Err(Error::Study);
        }
        let Some(&(sum, observations)) = self.bins.get(&self.bin(sample)) else {
            return Ok(None);
        };
        let adjustment =
            PyContext::default28().div(&sum, &Dec::parse(&observations.to_string())?)?;
        Ok(Some(Estimate {
            observations,
            adjustment,
            microprice: sample.mid.checked_add(&adjustment)?,
        }))
    }

    fn matches(&self, sample: &BookSample) -> bool {
        sample.coin == self.coin && sample.channel == self.channel
    }

    fn bin(&self, sample: &BookSample) -> (usize, usize) {
        (
            self.imbalance_edges
                .partition_point(|edge| !edge.compare(&sample.imbalance).is_gt()),
            self.spread_edges
                .partition_point(|edge| !edge.compare(&sample.spread).is_gt()),
        )
    }
}
