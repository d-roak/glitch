//! Exploratory clock sensitivity of a verified Hyperliquid BBO window.
#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Dimensionless HY statistics.

use std::cmp::Ordering;

use glitch_data::lead_lag::{PairReplay, PairRequest, PairedQuotes, Quote, VerifiedArchive};
use glitch_num::{Dec, RoundingMode};
use glitch_stats::lead_lag::{EstimateError, LagGrid, Sample, TrialOutcome, estimate};
use serde::{Deserialize, Serialize};
pub mod blocked;
pub mod returns;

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
    #[error(
        "chronological windows need positive duration and coverage limits and a gap greater than the source-age limit"
    )]
    Chronology,
    #[error("replays must match the declared windows and required verified archive provenance")]
    MismatchedReplay,
    #[error("timestamp shifts must be nonempty, strictly increasing and outside the lag-grid span")]
    ShiftGrid,
    #[error(
        "block windows must be distinct ordered UTC-aligned 10-minute bins with common limits and shorter lags"
    )]
    BlockWindows,
    #[error("follower orders must be distinct nonidentity permutations of all declared blocks")]
    BlockOrders,
    #[error("exhaustive permutation ranks require every nonidentity follower order")]
    IncompletePermutationCensus,
    #[error("day windows must start at the same UTC time on distinct days")]
    DayWindows,
    #[error("declare one distinct archive per day window")]
    DayArchives,
    #[error(transparent)]
    Grid(#[from] EstimateError),
    #[error("declared quantum is outside the decimal arithmetic range")]
    Quantum(#[source] glitch_num::NumError),
}

impl Declaration {
    fn quantum(&self) -> Result<Dec, StudyError> {
        self.grid.validate()?;
        Dec::parse(&format!("1e{}", self.quantum_exponent)).map_err(StudyError::Quantum)
    }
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
    (btc, follower): (&[Quote], &[Quote]),
    clock: Clock,
    quantum: &Dec,
    zero: &Dec,
    follower_shift_ms: i128,
) -> Option<glitch_stats::lead_lag::Report> {
    let to_levels = |quotes| levels(quotes, clock, declaration.quantum_exponent, quantum, zero);
    let mut follower = to_levels(follower)?;
    for sample in &mut follower {
        sample.time_ms = i64::try_from(i128::from(sample.time_ms) + follower_shift_ms).ok()?;
    }
    estimate(&declaration.grid, &to_levels(btc)?, &follower).ok()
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

fn quote_streams(quotes: &PairedQuotes) -> (&[Quote], &[Quote]) {
    (&quotes.btc, &quotes.follower)
}

fn evaluate_clocks(
    declaration: &Declaration,
    quotes: Option<(&[Quote], &[Quote])>,
    quantum: &Dec,
    zero: &Dec,
    follower_shift_ms: i128,
) -> [ClockReport; 2] {
    [Clock::Source, Clock::Receipt].map(|clock| {
        let Some(quotes) = quotes else {
            return failed_clock(&declaration.grid, clock, Outcome::Unavailable {});
        };
        let Some(result) =
            evaluate_clock(declaration, quotes, clock, quantum, zero, follower_shift_ms)
        else {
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
    })
}

/// Evaluate the declared grid twice on the same verified paired archive replay.
/// Retain the last archived book at each tied timestamp independently for each clock.
/// # Errors
/// Returns an error if the declaration's lag grid or quantum is invalid.
pub fn evaluate(declaration: &Declaration, replay: &PairReplay) -> Result<Report, StudyError> {
    let quantum = declaration.quantum()?;
    let zero = Dec::parse("0").map_err(StudyError::Quantum)?;
    let quotes = replay.quotes.as_ref();
    let clocks = evaluate_clocks(declaration, quotes.map(quote_streams), &quantum, &zero, 0);
    Ok(Report {
        declaration: declaration.clone(),
        archive: replay.archive.clone(),
        request: replay.request,
        max_receipt_age_ms: quotes.map(|value| value.max_receipt_age_ms),
        max_clock_divergence_ms: quotes.map(|value| value.max_clock_divergence_ms),
        clocks,
    })
}

/// Freeze equal-duration receipt windows and a common estimator before reading
/// either block. The archive replay independently checks each window.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChronologicalDeclaration {
    pub estimator: Declaration,
    pub early: PairRequest,
    pub later_start_ms: u64,
}

impl ChronologicalDeclaration {
    /// Build the two inclusive requests for `read_pair`.
    /// # Errors
    /// Rejects invalid estimator parameters, windows, and insufficient separation.
    pub fn requests(&self) -> Result<[PairRequest; 2], StudyError> {
        self.estimator.quantum()?;
        let early = self.early;
        let duration = early
            .end_ms
            .checked_sub(early.start_ms)
            .filter(|&value| value > 0)
            .ok_or(StudyError::Chronology)?;
        // A later quote can be timestamped up to max_source_age_ms before
        // receipt. Strict separation keeps even the source-clock endpoints disjoint.
        let separated = self
            .later_start_ms
            .checked_sub(early.end_ms)
            .is_some_and(|gap| gap > early.max_source_age_ms);
        if !separated || early.max_source_age_ms == 0 || early.max_quote_gap_ms == 0 {
            return Err(StudyError::Chronology);
        }
        let end_ms = self
            .later_start_ms
            .checked_add(duration)
            .ok_or(StudyError::Chronology)?;
        Ok([
            early,
            PairRequest {
                start_ms: self.later_start_ms,
                end_ms,
                ..early
            },
        ])
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stability {
    SamePeaks,
    ChangedPeaks,
    Unavailable,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceClass {
    Exploratory,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChronologicalReport {
    pub declaration: ChronologicalDeclaration,
    pub evidence_class: EvidenceClass,
    pub early: Report,
    pub later: Report,
    /// Same order as the clock reports in both blocks (source, receipt).
    pub stability: [Stability; 2],
}

/// Compare two replays produced by `read_pair` from the same verified capture.
/// Each block uses its own increments and keeps every declared lag.
/// # Errors
/// Returns an error for an invalid declaration or mismatched replay provenance
/// or requests.
pub fn evaluate_chronological(
    declaration: &ChronologicalDeclaration,
    early: &PairReplay,
    later: &PairReplay,
) -> Result<ChronologicalReport, StudyError> {
    if declaration.requests()? != [early.request, later.request] || early.archive != later.archive {
        return Err(StudyError::MismatchedReplay);
    }
    let early = evaluate(&declaration.estimator, early)?;
    let later = evaluate(&declaration.estimator, later)?;
    let [early_source, early_receipt] = &early.clocks;
    let [later_source, later_receipt] = &later.clocks;
    let stability =
        [(early_source, later_source), (early_receipt, later_receipt)].map(|(first, second)| {
            let first = &first.best_lags_ms;
            let second = &second.best_lags_ms;
            if first.is_empty() || second.is_empty() {
                Stability::Unavailable
            } else if first == second {
                Stability::SamePeaks
            } else {
                Stability::ChangedPeaks
            }
        });
    Ok(ChronologicalReport {
        declaration: declaration.clone(),
        evidence_class: EvidenceClass::Exploratory,
        early,
        later,
        stability,
    })
}

/// Freeze the receipt window, lag grid and timestamp shifts together.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShiftDeclaration {
    pub estimator: Declaration,
    pub request: PairRequest,
    /// Added to follower times. Strictly increasing, with magnitude greater
    /// than the difference between the largest and smallest evaluated lag.
    pub follower_shifts_ms: Vec<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShiftTrial {
    pub follower_shift_ms: i64,
    pub clocks: [ClockReport; 2],
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShiftReport {
    pub declaration: ShiftDeclaration,
    pub evidence_class: EvidenceClass,
    pub observed: Report,
    pub placebos: Vec<ShiftTrial>,
}

/// Translate the follower's timestamps without changing its increments.
/// Reuse the observed lag grid and report all rows for both clocks.
/// # Errors
/// Rejects invalid estimator or shift grids and mismatched replay requests.
pub fn evaluate_shifts(
    declaration: &ShiftDeclaration,
    replay: &PairReplay,
) -> Result<ShiftReport, StudyError> {
    let estimator = &declaration.estimator;
    let quantum = estimator.quantum()?;
    let lags = &estimator.grid.lags_ms;
    let (Some(first), Some(last)) = (lags.first(), lags.last()) else {
        return Err(StudyError::ShiftGrid);
    };
    let span = first.abs_diff(*last);
    let shifts = &declaration.follower_shifts_ms;
    if shifts.is_empty()
        || shifts
            .windows(2)
            .any(|pair| matches!(pair, [a, b] if a >= b))
        || shifts.iter().any(|shift| shift.unsigned_abs() <= span)
    {
        return Err(StudyError::ShiftGrid);
    }
    if replay.request != declaration.request {
        return Err(StudyError::MismatchedReplay);
    }

    let observed = evaluate(estimator, replay)?;
    let zero = Dec::parse("0").map_err(StudyError::Quantum)?;
    let quotes = replay.quotes.as_ref();
    let placebos = shifts
        .iter()
        .map(|&follower_shift_ms| ShiftTrial {
            follower_shift_ms,
            clocks: evaluate_clocks(
                estimator,
                quotes.map(quote_streams),
                &quantum,
                &zero,
                i128::from(follower_shift_ms),
            ),
        })
        .collect();
    Ok(ShiftReport {
        declaration: declaration.clone(),
        evidence_class: EvidenceClass::Exploratory,
        observed,
        placebos,
    })
}
