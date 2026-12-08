//! Causal finite-horizon direction diagnostics on quality-qualified pairs.

#![allow(clippy::disallowed_types, clippy::float_arithmetic)] // Statistical estimator only, after the checked boundary.

use std::{cmp::Ordering, path::Path};

use glitch_num::{Dec, NumError, RoundingMode};
use serde::{Deserialize, Serialize};

use super::{BinnedMicroprice, Error, HorizonPair};
use crate::ticks::{
    ArchiveError,
    sampling::{SamplingPlan, sample_archive},
};

const BLOCK_MS: u64 = 600_000;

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

#[derive(Debug, thiserror::Error)]
pub enum EvaluationError {
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Model(#[from] Error),
}

/// Evaluate one declared variant on a finalized archive without network access.
pub fn evaluate_archive(
    capture: &Path,
    sampling: &SamplingPlan,
    logistic: &LogisticPlan,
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
    let folds = walk_forward(
        &sampling.coin,
        &sampling.channel,
        sampling.horizon_ms,
        logistic,
        &pairs,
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

fn score(training: &[Row], test: &[Row]) -> Option<FoldScores> {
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
        loss += (predict([intercept, a, b, c], row.features, scales) - label).powi(2);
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
        no_signal_brier: 0.25,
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
            scores: score(prior.split_at(training_rows).0, &test),
        });
        prior.extend(test);
        seen += block.len();
    }
    Ok(folds)
}
