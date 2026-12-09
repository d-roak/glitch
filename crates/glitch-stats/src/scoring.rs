//! Offline binary forecast diagnostics. Inputs are probabilities, never prices or sizes.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use std::{collections::BTreeMap, num::NonZeroUsize};

use serde::{Deserialize, Serialize};

use crate::daily_hac::{self, Coverage, DAY_MS, Interval};

const EPSILON: f64 = 1e-6;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelSource {
    Synthetic,
    HyperliquidProxy,
    PolymarketSettlement,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub label_source: LabelSource,
    pub base_rate: f64,
    pub base_rate_known_at_ms: i64,
    pub bins: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Dataset {
    pub label_source: LabelSource,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub label_source: LabelSource,
    /// Storage time of the forecast and all supplied baseline probabilities.
    pub forecast_at_ms: i64,
    pub settles_at_ms: i64,
    pub outcome: bool,
    pub model: f64,
    pub market_mid: Option<f64>,
    pub market_ask: Option<f64>,
    pub normal_scenario: Option<f64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScoreError {
    Empty,
    LabelSource,
    Chronology,
    Probability,
    Bins,
    IncompleteBaseline,
}

impl std::fmt::Display for ScoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "no forecast rows",
            Self::LabelSource => "inconsistent label source",
            Self::Chronology => "invalid forecast, base rate, or settlement time",
            Self::Probability => "probability outside [0, 1]",
            Self::Bins => "bin count must be positive",
            Self::IncompleteBaseline => "baseline does not cover the evaluation rows",
        })
    }
}

impl std::error::Error for ScoreError {}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub label_source: LabelSource,
    pub row_count: usize,
    pub equal_width_bins: u16,
    pub numeric_format: NumericFormat,
    pub model: Losses,
    pub baselines: Baselines,
    pub murphy: Murphy,
    pub ece: f64,
    pub bins: Vec<ReliabilityBin>,
    pub isotonic: Vec<IsotonicBlock>,
}

/// All numeric report fields except counts and bin indices use IEEE-754 binary64.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NumericFormat {
    Binary64ExceptCountsAndIndices,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Losses {
    pub brier: f64,
    pub log_loss: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub brier: f64,
    pub log_loss: f64,
    /// Absent when the baseline Brier score is zero or the ratio overflows binary64.
    pub brier_skill: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Baselines {
    pub base_rate: Comparison,
    pub half: Comparison,
    pub market_mid: Option<Comparison>,
    pub market_ask: Option<Comparison>,
    pub normal_scenario: Option<Comparison>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Murphy {
    pub binned_brier: f64,
    pub reliability: f64,
    pub resolution: f64,
    pub uncertainty: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReliabilityBin {
    pub bin_index: u16,
    pub count: usize,
    pub mean_probability: f64,
    pub observed_rate: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertainty: Option<ReliabilityUncertainty>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReliabilityUncertainty {
    pub hac_lags: NonZeroUsize,
    pub observed_days: usize,
    pub span_days: u64,
    /// Absent if bin coverage or variance is insufficient.
    pub interval_95: Option<Interval>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IsotonicBlock {
    pub low_probability: f64,
    pub high_probability: f64,
    pub observed_rate: f64,
    pub count: usize,
}

pub(crate) fn probability(p: f64) -> Result<(), ScoreError> {
    if (0.0..=1.0).contains(&p) {
        Ok(())
    } else {
        Err(ScoreError::Probability)
    }
}

fn validate(config: &Config, data: &Dataset) -> Result<(), ScoreError> {
    if data.rows.is_empty() {
        return Err(ScoreError::Empty);
    }
    if config.bins == 0 {
        return Err(ScoreError::Bins);
    }
    if config.label_source != data.label_source {
        return Err(ScoreError::LabelSource);
    }
    probability(config.base_rate)?;
    let mut previous = config.base_rate_known_at_ms;
    for row in &data.rows {
        if row.label_source != data.label_source {
            return Err(ScoreError::LabelSource);
        }
        if row.forecast_at_ms < previous || row.forecast_at_ms >= row.settles_at_ms {
            return Err(ScoreError::Chronology);
        }
        previous = row.forecast_at_ms;
        probability(row.model)?;
        for p in [row.market_mid, row.market_ask, row.normal_scenario]
            .into_iter()
            .flatten()
        {
            probability(p)?;
        }
    }
    Ok(())
}

pub fn evaluate(config: &Config, data: &Dataset) -> Result<Report, ScoreError> {
    evaluate_with_reliability(config, data, None)
}

pub(crate) fn evaluate_with_reliability(
    config: &Config,
    data: &Dataset,
    reliability_hac_lags: Option<NonZeroUsize>,
) -> Result<Report, ScoreError> {
    validate(config, data)?;
    let model = losses(
        data.rows.iter().map(|row| (row.model, row.outcome)),
        data.rows.len(),
    );
    let reference = |p| {
        compare(
            model,
            losses(
                data.rows.iter().map(|row| (p, row.outcome)),
                data.rows.len(),
            ),
        )
    };
    let market_required = data.label_source == LabelSource::PolymarketSettlement;
    let baselines = Baselines {
        base_rate: reference(config.base_rate),
        half: reference(0.5),
        market_mid: baseline(&data.rows, model, |row| row.market_mid, market_required)?,
        market_ask: baseline(&data.rows, model, |row| row.market_ask, market_required)?,
        normal_scenario: baseline(&data.rows, model, |row| row.normal_scenario, false)?,
    };
    let (murphy, ece, bins) = binned(&data.rows, config.bins, reliability_hac_lags);
    Ok(Report {
        label_source: data.label_source,
        row_count: data.rows.len(),
        equal_width_bins: config.bins,
        numeric_format: NumericFormat::Binary64ExceptCountsAndIndices,
        model,
        baselines,
        murphy,
        ece,
        bins,
        isotonic: isotonic(&data.rows),
    })
}

fn baseline(
    rows: &[Row],
    model: Losses,
    forecast: impl Fn(&Row) -> Option<f64>,
    required: bool,
) -> Result<Option<Comparison>, ScoreError> {
    let count = rows.iter().filter(|row| forecast(row).is_some()).count();
    match count {
        0 if !required => Ok(None),
        count if count == rows.len() => {
            let pairs = rows
                .iter()
                .filter_map(|row| forecast(row).map(|p| (p, row.outcome)));
            Ok(Some(compare(model, losses(pairs, count))))
        }
        _ => Err(ScoreError::IncompleteBaseline),
    }
}

fn compare(model: Losses, baseline: Losses) -> Comparison {
    Comparison {
        brier: baseline.brier,
        log_loss: baseline.log_loss,
        brier_skill: (baseline.brier > 0.0)
            .then(|| 1.0 - model.brier / baseline.brier)
            .filter(|skill| skill.is_finite()),
    }
}

fn square(x: f64) -> f64 {
    x * x
}

// Range reduction into [2/3, 4/3), followed by the convergent atanh series for ln.
// Clipping bounds the number of reductions (at most 20), and |z| <= 1/5.
// Fixed operation order avoids platform-specific system libm implementations.
fn negative_log(mut p: f64) -> f64 {
    let mut shifts = 0;
    while p < 2.0 / 3.0 {
        p *= 2.0;
        shifts += 1;
    }
    let z = (p - 1.0) / (p + 1.0);
    let z_squared = square(z);
    let mut power = z;
    let mut sum = 0.0;
    for term in (1..=35).step_by(2) {
        sum += power / f64::from(term);
        power *= z_squared;
    }
    f64::from(shifts) * std::f64::consts::LN_2 - 2.0 * sum
}

pub(crate) fn brier(p: f64, outcome: bool) -> f64 {
    square(p - f64::from(u8::from(outcome)))
}

pub(crate) fn log_loss(p: f64, outcome: bool) -> f64 {
    let clipped = p.clamp(EPSILON, 1.0 - EPSILON);
    negative_log(if outcome { clipped } else { 1.0 - clipped })
}

fn losses(pairs: impl Iterator<Item = (f64, bool)>, count: usize) -> Losses {
    let mut losses = Losses::default();
    for (p, outcome) in pairs {
        losses.brier += brier(p, outcome);
        losses.log_loss += log_loss(p, outcome);
    }
    losses.brier /= count as f64;
    losses.log_loss /= count as f64;
    losses
}

#[derive(Default)]
struct Bin {
    forecasts: f64,
    events: usize,
    count: usize,
    days: BTreeMap<i64, BinDay>,
}

#[derive(Default)]
struct BinDay {
    events: usize,
    rows: usize,
}

fn binned(
    rows: &[Row],
    bin_count: u16,
    reliability_hac_lags: Option<NonZeroUsize>,
) -> (Murphy, f64, Vec<ReliabilityBin>) {
    let mut bins = BTreeMap::<u16, Bin>::new();
    for row in rows {
        // Right-closed equal-width bins, with probability zero in the first bin.
        let index = ((row.model * f64::from(bin_count)).ceil() as u16).saturating_sub(1);
        let bin = bins.entry(index).or_default();
        bin.forecasts += row.model;
        bin.events += usize::from(row.outcome);
        bin.count += 1;
        if reliability_hac_lags.is_some() {
            let day = bin
                .days
                .entry(row.forecast_at_ms.div_euclid(DAY_MS))
                .or_default();
            day.events += usize::from(row.outcome);
            day.rows += 1;
        }
    }
    let events: usize = bins.values().map(|bin| bin.events).sum();
    let rate = events as f64 / rows.len() as f64;
    let mut murphy = Murphy {
        binned_brier: 0.0,
        reliability: 0.0,
        resolution: 0.0,
        uncertainty: rate * (1.0 - rate),
    };
    let mut ece = 0.0;
    let mut reliability_bins = Vec::with_capacity(bins.len());
    for (bin_index, bin) in bins {
        let mean = bin.forecasts / bin.count as f64;
        let observed = bin.events as f64 / bin.count as f64;
        let weight = bin.count as f64 / rows.len() as f64;
        murphy.binned_brier +=
            weight * (observed * square(1.0 - mean) + (1.0 - observed) * square(mean));
        murphy.reliability += weight * square(mean - observed);
        murphy.resolution += weight * square(observed - rate);
        ece += weight * (mean - observed).abs();
        reliability_bins.push(ReliabilityBin {
            bin_index,
            count: bin.count,
            mean_probability: mean,
            observed_rate: observed,
            uncertainty: reliability_hac_lags.map(|lags| bin_uncertainty(&bin, observed, lags)),
        });
    }
    (murphy, ece, reliability_bins)
}

fn bin_uncertainty(bin: &Bin, observed: f64, lags: NonZeroUsize) -> ReliabilityUncertainty {
    let coverage = Coverage::new(&bin.days);
    let interval_95 = daily_hac::margin(coverage, lags, bin.count, || {
        bin.days
            .values()
            .map(|day| daily_hac::center(day.events as f64, day.rows as f64 * observed))
    })
    .map(|margin| Interval {
        lower: (observed - margin).max(0.0),
        upper: (observed + margin).min(1.0),
    });
    ReliabilityUncertainty {
        hac_lags: lags,
        observed_days: coverage.observed_days,
        span_days: coverage.span_days,
        interval_95,
    }
}

struct Pool {
    low: f64,
    high: f64,
    events: usize,
    count: usize,
}

pub(crate) fn isotonic(rows: &[Row]) -> Vec<IsotonicBlock> {
    let mut pairs: Vec<_> = rows
        .iter()
        .map(|row| {
            let p = if row.model == 0.0 { 0.0 } else { row.model };
            (p, row.outcome)
        })
        .collect();
    pairs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut pools: Vec<Pool> = Vec::new();
    for tied in pairs.chunk_by(|a, b| a.0 == b.0) {
        let Some(&(p, _)) = tied.first() else {
            continue;
        };
        let mut pool = Pool {
            low: p,
            high: p,
            events: tied.iter().filter(|(_, outcome)| *outcome).count(),
            count: tied.len(),
        };
        while pools.last().is_some_and(|previous| {
            previous.events as u128 * pool.count as u128
                >= pool.events as u128 * previous.count as u128
        }) {
            if let Some(previous) = pools.pop() {
                pool.low = previous.low;
                pool.count += previous.count;
                pool.events += previous.events;
            }
        }
        pools.push(pool);
    }
    pools
        .into_iter()
        .map(|pool| IsotonicBlock {
            low_probability: pool.low,
            high_probability: pool.high,
            observed_rate: pool.events as f64 / pool.count as f64,
            count: pool.count,
        })
        .collect()
}
