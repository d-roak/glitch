//! Exploratory clock sensitivity of a verified Hyperliquid BBO window.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless HY statistics.

use std::cmp::Ordering;

use glitch_data::lead_lag::{PairReplay, PairRequest, PairedQuotes, Quote, VerifiedArchive};
use glitch_num::{Dec, RoundingMode};
use glitch_stats::lead_lag::{EstimateError, LagGrid, Sample, TrialOutcome, estimate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration {
    pub grid: LagGrid,
    /// Power of ten used as a common price quantum for both series.
    pub quantum_exponent: i32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Source,
    Receipt,
}

impl Clock {
    const fn time(self, quote: &Quote) -> u64 {
        match self {
            Self::Source => quote.source_ms,
            Self::Receipt => quote.receipt_ms,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub declaration: Declaration,
    pub archive: VerifiedArchive,
    pub request: PairRequest,
    pub max_receipt_age_ms: Option<u64>,
    pub max_clock_divergence_ms: Option<u64>,
    pub clocks: [ClockReport; 2],
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClockReport {
    pub clock: Clock,
    pub best_lags_ms: Vec<i64>,
    pub trials: Vec<Trial>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Trial {
    pub lag_ms: i64,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    Estimated { result: TrialOutcome },
    Unavailable {},
    InvalidSamples {},
}

#[derive(Debug, thiserror::Error)]
pub enum StudyError {
    #[error(transparent)]
    Grid(#[from] EstimateError),
    #[error("declared quantum is outside the decimal arithmetic range")]
    Quantum(#[source] glitch_num::NumError),
}

// The first retained midpoint is the exact decimal origin. Keep centered
// integer counts within ±2^52 so even a difference of two counts is exact.
fn levels(
    quotes: &[Quote],
    clock: Clock,
    exponent: i32,
    quantum: &Dec,
    zero: &Dec,
) -> Option<Vec<Sample>> {
    let mut origin = None;
    let mut samples = Vec::new();
    for (index, quote) in quotes.iter().enumerate() {
        let time = clock.time(quote);
        match quotes
            .get(index + 1)
            .map(|next| time.cmp(&clock.time(next)))
        {
            Some(Ordering::Equal) => continue,
            Some(Ordering::Greater) => return None,
            _ => {}
        }
        let midpoint = Dec::parse(&quote.midpoint).ok()?;
        if midpoint.compare(zero) != Ordering::Greater {
            return None;
        }
        let delta = midpoint.checked_sub(origin.get_or_insert(midpoint)).ok()?;
        let count = delta.div_round(quantum, 0, RoundingMode::Down).ok()?;
        let level = count.to_canonical_string().parse::<f64>().ok()?;
        if !level.is_finite() || level.abs() > 4_503_599_627_370_496.0 {
            return None;
        }
        let restored = Dec::parse(&format!("{level:.0}e{exponent}")).ok()?;
        if restored.compare(&delta) != Ordering::Equal {
            return None;
        }
        samples.push(Sample {
            time_ms: i64::try_from(time).ok()?,
            level,
        });
    }
    Some(samples)
}

fn evaluate_clock(
    declaration: &Declaration,
    quotes: &PairedQuotes,
    clock: Clock,
    quantum: &Dec,
    zero: &Dec,
) -> Option<glitch_stats::lead_lag::Report> {
    let to_levels = |quotes| levels(quotes, clock, declaration.quantum_exponent, quantum, zero);
    estimate(
        &declaration.grid,
        &to_levels(&quotes.btc)?,
        &to_levels(&quotes.follower)?,
    )
    .ok()
}

fn failed_clock(grid: &LagGrid, clock: Clock, outcome: Outcome) -> ClockReport {
    ClockReport {
        clock,
        best_lags_ms: Vec::new(),
        trials: grid
            .lags_ms
            .iter()
            .map(|&lag_ms| Trial {
                lag_ms,
                outcome: outcome.clone(),
            })
            .collect(),
    }
}

/// Evaluate the declared grid twice on the same verified replay from
/// `glitch_collect::ticks::lead_lag::read_pair`. Retain the last archived book
/// at each tied timestamp independently for each clock. This is retrospective.
/// # Errors
/// Returns an error if the declaration's lag grid or quantum is invalid.
pub fn evaluate(declaration: &Declaration, replay: &PairReplay) -> Result<Report, StudyError> {
    declaration.grid.validate()?;
    let quantum =
        Dec::parse(&format!("1e{}", declaration.quantum_exponent)).map_err(StudyError::Quantum)?;
    let zero = Dec::parse("0").map_err(StudyError::Quantum)?;
    let quotes = replay.quotes.as_ref();
    let clocks = [Clock::Source, Clock::Receipt].map(|clock| {
        let Some(quotes) = quotes else {
            return failed_clock(&declaration.grid, clock, Outcome::Unavailable {});
        };
        let Some(result) = evaluate_clock(declaration, quotes, clock, &quantum, &zero) else {
            return failed_clock(&declaration.grid, clock, Outcome::InvalidSamples {});
        };
        ClockReport {
            clock,
            best_lags_ms: result.best_lags_ms,
            trials: result
                .trials
                .into_iter()
                .map(|trial| Trial {
                    lag_ms: trial.lag_ms,
                    outcome: Outcome::Estimated {
                        result: trial.outcome,
                    },
                })
                .collect(),
        }
    });
    Ok(Report {
        declaration: declaration.clone(),
        archive: replay.archive.clone(),
        request: replay.request,
        max_receipt_age_ms: quotes.map(|value| value.max_receipt_age_ms),
        max_clock_divergence_ms: quotes.map(|value| value.max_clock_divergence_ms),
        clocks,
    })
}
