//! Causal finite-horizon direction diagnostics on quality-qualified pairs.

#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Statistical estimator only, after the checked boundary.

use std::{cmp::Ordering, path::Path};

use glitch_num::{Dec, NumError, RoundingMode};
use glitch_stats::permutation::{
    PermutationError, PermutationPlan, PermutationReport, blocked_permutation,
};
use serde::{Deserialize, Serialize};

use super::{BinnedMicroprice, Error, HorizonPair};
use crate::ticks::{
    ArchiveError,
    sampling::{SamplingPlan, sample_archive},
};

const BLOCK_MS: u64 = 600_000;
const NO_SIGNAL_BRIER: f64 = 0.25;
const BRIER_GAIN_UNIT: &str = "brier_gain_ppb";
const PPB: f64 = 1_000_000_000.0;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LogisticPlan {
    pub imbalance_edges: Vec<String>,
    pub spread_edges: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoldReport {
    pub start_ms: u64,
    pub pairs: usize,
    pub flat_labels: usize,
    pub missing_adjustments: usize,
    pub training_rows: usize,
    pub eligible_test_rows: usize,
    pub scores: Option<FoldScores>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoldScores {
    pub rows: usize,
    pub logistic_brier: f64,
    pub no_signal_brier: f64,
    /// Absent in reports written before the matched direction control was added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_control: Option<ThresholdControlScores>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ThresholdControlScores {
    pub up_calls: usize,
    pub down_calls: usize,
    pub abstentions: usize,
    pub brier: f64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveReport {
    pub declaration_sha256: String,
    pub summary_sha256: String,
    pub sampling_plan: SamplingPlan,
    pub logistic_plan: LogisticPlan,
    pub unavailable_triggers: Vec<u64>,
    pub folds: Vec<FoldReport>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GuardedArchiveReport {
    pub evaluation: ArchiveReport,
    pub permutation: PermutationOutcome,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum PermutationOutcome {
    Scored {
        report: PermutationReport,
    },
    Unavailable {
        plan: PermutationPlan,
        expected_rows: usize,
        matched_rows: usize,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum EvaluationError {
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Model(#[from] Error),
    #[error(
        "permutation needs one UTC ten-minute fold, a regular cadence of at least one second, the sampling horizon, brier_gain_ppb units and at most 10,000 draws"
    )]
    InvalidPermutationPlan,
    #[error(transparent)]
    Permutation(#[from] PermutationError),
}

/// Evaluate one declared variant on a finalized archive without network access.
pub fn evaluate_archive(
    capture: &Path,
    sampling: &SamplingPlan,
    logistic: &LogisticPlan,
) -> Result<ArchiveReport, EvaluationError> {
    evaluate_archive_inner(capture, sampling, logistic, |_, _, _| {})
}

/// Evaluate the archive and test fixed predictions from one predeclared fold.
/// Do not pool folds: predictions in later folds may depend on earlier labels.
pub fn evaluate_archive_with_permutation(
    capture: &Path,
    sampling: &SamplingPlan,
    logistic: &LogisticPlan,
    plan: &PermutationPlan,
) -> Result<GuardedArchiveReport, EvaluationError> {
    let expected_rows = validate_permutation(plan, sampling.horizon_ms)?;
    let mut predictions = Vec::new();
    let evaluation =
        evaluate_archive_inner(capture, sampling, logistic, |at_ms, probability, up| {
            if at_ms
                .checked_sub(plan.first_bar_ms)
                .is_some_and(|offset| offset < BLOCK_MS && offset.is_multiple_of(plan.bar_ms))
            {
                predictions.push((probability, up));
            }
        })?;
    Ok(GuardedArchiveReport {
        evaluation,
        permutation: permutation_score(plan, expected_rows, &predictions)?,
    })
}

fn validate_permutation(plan: &PermutationPlan, horizon_ms: u64) -> Result<usize, EvaluationError> {
    if !plan.first_bar_ms.is_multiple_of(BLOCK_MS)
        || plan.bar_ms < 1000
        || !BLOCK_MS.is_multiple_of(plan.bar_ms)
        || plan.label_horizon_ms != horizon_ms
        || plan.score_unit != BRIER_GAIN_UNIT
        || plan.draws > 10_000
    {
        return Err(EvaluationError::InvalidPermutationPlan);
    }
    let rows = (BLOCK_MS / plan.bar_ms) as usize;
    plan.validate(rows)?;
    Ok(rows)
}

fn permutation_score(
    plan: &PermutationPlan,
    expected_rows: usize,
    predictions: &[(f64, bool)],
) -> Result<PermutationOutcome, PermutationError> {
    if predictions.len() != expected_rows {
        return Ok(PermutationOutcome::Unavailable {
            plan: plan.clone(),
            expected_rows,
            matched_rows: predictions.len(),
        });
    }
    let report = blocked_permutation(plan, expected_rows, |order| {
        let mut squared_error = 0.0;
        for ((probability, _), source) in predictions.iter().zip(order) {
            let (_, up) = predictions.get(*source)?;
            squared_error += (probability - f64::from(*up)).powi(2);
        }
        let gain = NO_SIGNAL_BRIER - squared_error / expected_rows as f64;
        Some((gain * PPB).round_ties_even() as i64)
    })?;
    Ok(PermutationOutcome::Scored { report })
}

fn evaluate_archive_inner(
    capture: &Path,
    sampling: &SamplingPlan,
    logistic: &LogisticPlan,
    on_prediction: impl FnMut(u64, f64, bool),
) -> Result<ArchiveReport, EvaluationError> {
    let sampled = sample_archive(capture, sampling)?;
    let mut pairs = Vec::new();
    let mut unavailable_triggers = Vec::new();
    for row in sampled.rows {
        match row.pair {
            Some(pair) => pairs.push(pair),
            None => unavailable_triggers.push(row.trigger_ms),
        }
    }
    let folds = walk_forward_inner(
        &sampling.coin,
        &sampling.channel,
        sampling.horizon_ms,
        logistic,
        &pairs,
        on_prediction,
    )?;
    Ok(ArchiveReport {
        declaration_sha256: sampled.archive.declaration_sha256,
        summary_sha256: sampled.archive.summary_sha256,
        sampling_plan: sampled.plan,
        logistic_plan: logistic.clone(),
        unavailable_triggers,
        folds,
    })
}

struct Row {
    at_ms: u64,
    end_ms: u64,
    features: [f64; 3],
    up: bool,
    threshold_call: Option<bool>,
}

fn statistical_feature(value: Dec) -> Result<f64, NumError> {
    let rounded = value.quantize(-12, RoundingMode::HalfEven)?;
    let float: f64 = rounded
        .to_canonical_string()
        .parse()
        .map_err(|_| NumError::InexactConversion)?;
    if float.is_finite() && Dec::parse(&float.to_string())?.compare(&rounded).is_eq() {
        Ok(float)
    } else {
        Err(NumError::InexactConversion)
    }
}

fn sigmoid(value: f64) -> f64 {
    1.0 / (1.0 + (-value).exp())
}

fn predict(weights: [f64; 4], features: [f64; 3], scales: [f64; 3]) -> f64 {
    let [mut logit, slopes @ ..] = weights;
    for ((value, scale), weight) in features.into_iter().zip(scales).zip(slopes) {
        logit += (value / scale) * weight;
    }
    sigmoid(logit)
}

fn score(
    training: &[Row],
    test: &[Row],
    mut on_prediction: impl FnMut(u64, f64, bool),
) -> Option<FoldScores> {
    if test.is_empty() || !training.iter().any(|row| row.up) || training.iter().all(|row| row.up) {
        return None;
    }
    let mut scales = [1.0_f64; 3];
    for row in training {
        for (scale, value) in scales.iter_mut().zip(row.features) {
            *scale = scale.max(value.abs());
        }
    }
    let mut intercept = 0.0;
    let mut slopes = [0.0; 3];
    // Full-batch descent on mean log loss with an L2 penalty on slopes.
    for _ in 0..256 {
        let mut intercept_gradient = 0.0;
        let mut slope_gradients = [0.0; 3];
        let [a, b, c] = slopes;
        for row in training {
            let error = predict([intercept, a, b, c], row.features, scales) - f64::from(row.up);
            intercept_gradient += error;
            for ((slope, value), scale) in slope_gradients.iter_mut().zip(row.features).zip(scales)
            {
                *slope += error * (value / scale);
            }
        }
        intercept -= 0.5 * intercept_gradient / training.len() as f64;
        for (weight, slope) in slopes.iter_mut().zip(slope_gradients) {
            *weight -= 0.5 * (slope / training.len() as f64 + 0.01 * *weight);
        }
    }
    let [a, b, c] = slopes;
    let mut loss = 0.0;
    let mut control = ThresholdControlScores {
        up_calls: 0,
        down_calls: 0,
        abstentions: 0,
        brier: 0.0,
    };
    for row in test {
        let label = f64::from(row.up);
        let probability = predict([intercept, a, b, c], row.features, scales);
        on_prediction(row.at_ms, probability, row.up);
        loss += (probability - label).powi(2);
        let control_probability = match row.threshold_call {
            Some(true) => {
                control.up_calls += 1;
                1.0
            }
            Some(false) => {
                control.down_calls += 1;
                0.0
            }
            None => {
                control.abstentions += 1;
                0.5
            }
        };
        control.brier += (control_probability - label).powi(2);
    }
    control.brier /= test.len() as f64;
    Some(FoldScores {
        rows: test.len(),
        logistic_brier: loss / test.len() as f64,
        no_signal_brier: NO_SIGNAL_BRIER,
        threshold_control: Some(control),
    })
}

/// Score populated UTC ten-minute blocks. Each block's micro-price fit uses
/// only labels ending before that block. The logistic fit uses these frozen
/// historical features and purges labels ending at or after the test cutoff.
pub fn walk_forward(
    coin: &str,
    channel: &str,
    horizon_ms: u64,
    plan: &LogisticPlan,
    pairs: &[HorizonPair],
) -> Result<Vec<FoldReport>, Error> {
    walk_forward_inner(coin, channel, horizon_ms, plan, pairs, |_, _, _| {})
}

fn walk_forward_inner(
    coin: &str,
    channel: &str,
    horizon_ms: u64,
    plan: &LogisticPlan,
    pairs: &[HorizonPair],
    mut on_prediction: impl FnMut(u64, f64, bool),
) -> Result<Vec<FoldReport>, Error> {
    let parse = |edges: &[String]| {
        edges
            .iter()
            .map(|edge| Dec::parse(edge))
            .collect::<Result<Vec<_>, _>>()
    };
    let imbalance_edges = parse(&plan.imbalance_edges)?;
    let spread_edges = parse(&plan.spread_edges)?;
    let fit = |cutoff, history| {
        BinnedMicroprice::fit(
            coin,
            channel,
            horizon_ms,
            imbalance_edges.clone(),
            spread_edges.clone(),
            cutoff,
            history,
        )
    };
    // Validate the entire input before splitting it, including global ordering.
    fit(0, pairs)?;
    let zero = Dec::parse("0")?;
    let up_threshold = Dec::parse("0.6")?;
    let down_threshold = Dec::parse("-0.6")?;
    let mut prior = Vec::<Row>::new();
    let mut folds = Vec::new();
    let mut seen = 0;
    for block in pairs.chunk_by(|a, b| a.start.at_ms / BLOCK_MS == b.start.at_ms / BLOCK_MS) {
        let Some(first) = block.first() else { continue };
        let start_ms = first.start.at_ms / BLOCK_MS * BLOCK_MS;
        let microprice = fit(start_ms, pairs.split_at(seen).0)?;
        let mut test = Vec::new();
        let mut flat_labels = 0;
        let mut missing_adjustments = 0;
        for pair in block {
            let direction = pair.change.compare(&zero);
            if direction == Ordering::Equal {
                flat_labels += 1;
                continue;
            }
            let Some(estimate) = microprice.estimate(&pair.start)? else {
                missing_adjustments += 1;
                continue;
            };
            let imbalance = pair.start.imbalance;
            let threshold_call = if imbalance.compare(&up_threshold).is_ge() {
                Some(true)
            } else if imbalance.compare(&down_threshold).is_le() {
                Some(false)
            } else {
                None
            };
            test.push(Row {
                at_ms: pair.start.at_ms,
                end_ms: pair.end_ms,
                features: [
                    statistical_feature(imbalance)?,
                    statistical_feature(pair.start.spread)?,
                    statistical_feature(estimate.adjustment)?,
                ],
                up: direction == Ordering::Greater,
                threshold_call,
            });
        }
        let training_rows = prior.partition_point(|row| row.end_ms < start_ms);
        folds.push(FoldReport {
            start_ms,
            pairs: block.len(),
            flat_labels,
            missing_adjustments,
            training_rows,
            eligible_test_rows: test.len(),
            scores: score(prior.split_at(training_rows).0, &test, &mut on_prediction),
        });
        prior.extend(test);
        seen += block.len();
    }
    Ok(folds)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use glitch_stats::permutation::{BlockMode, Matching};

    fn plan() -> PermutationPlan {
        PermutationPlan {
            trial_id: "fixture".into(),
            score_unit: "brier_gain_ppb".into(),
            seed: 42,
            draws: 1000,
            alpha_ppm: 50_000,
            first_bar_ms: 1_200_000,
            bar_ms: 150_000,
            rows_per_block: 2,
            label_horizon_ms: 30_000,
            mode: BlockMode::Continuous,
            matching: Matching::Unrestricted {},
        }
    }

    #[test]
    fn null_shuffles_label_blocks_against_fixed_probabilities() {
        let plan = plan();
        let rows = [(1.0, true), (1.0, true), (0.0, false), (0.0, false)];
        let PermutationOutcome::Scored { report } = permutation_score(&plan, 4, &rows).unwrap()
        else {
            panic!("expected four matched predictions");
        };
        assert_eq!(report.observed_gain, 250_000_000);
        assert!(report.null_gains.contains(&-750_000_000));
        assert!(report.null_gains.contains(&250_000_000));
        assert_eq!(report.p_denominator, 1001);
        assert!(!report.reject_null);
        let PermutationOutcome::Unavailable { matched_rows, .. } =
            permutation_score(&plan, 4, rows.get(1..).unwrap()).unwrap()
        else {
            panic!("missing slots must withhold the test");
        };
        assert_eq!(matched_rows, 3);
    }

    #[test]
    fn rejects_misaligned_folds_and_incorrect_horizons() {
        let original = plan();
        assert_eq!(validate_permutation(&original, 30_000).unwrap(), 4);
        let mut plan = original.clone();
        plan.first_bar_ms += 1;
        assert!(validate_permutation(&plan, 30_000).is_err());
        assert!(validate_permutation(&original, 60_000).is_err());
        let mut plan = original;
        plan.rows_per_block = 3;
        assert!(validate_permutation(&plan, 30_000).is_err());
    }
}
