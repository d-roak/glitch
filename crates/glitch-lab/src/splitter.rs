//! Versioned row plans for offline evaluators. All folds belong to one trial.

use std::{iter, ops::Range};

use glitch_stats::validation::{self, Config, Interval, Split};

use crate::Outcome;

/// A verified contiguous row window. For hour-aligned blocks, the evaluator
/// must verify an hour-aligned origin and supply the number of bars per hour.
#[derive(Clone, Copy, Debug)]
pub struct SplitWindow {
    pub rows: usize,
    pub bars_per_hour: Option<usize>,
}

/// Half-open row ranges relative to the supplied window. Purged training and
/// CPCV test sets can have several disjoint ranges.
#[derive(Debug, Eq, PartialEq)]
pub struct Fold {
    pub train: Vec<Range<usize>>,
    pub validate: Vec<Range<usize>>,
    pub test: Vec<Range<usize>>,
}

#[derive(Debug)]
pub struct SplitPlan {
    pub folds: Vec<Fold>,
    pub cpcv_path_count: Option<usize>,
    pub warning: Option<&'static str>,
}

pub trait Splitter {
    fn splitter_id(&self) -> &'static str;
    fn version(&self) -> u32;
    fn folds(
        &self,
        window: SplitWindow,
        labels: Option<&[Interval]>,
    ) -> Result<SplitPlan, SplitError>;
}

#[derive(Clone, Copy, Debug)]
pub enum NamedSplitter {
    Chronological311V1,
    BlocksIndexV1,
    BlocksHourAlignedV1,
    PurgedWalkForward(Config),
    Cpcv(Config),
}

#[derive(Debug, thiserror::Error)]
pub enum SplitError {
    #[error("unavailable splitter: {0}")]
    UnavailableSplitter(String),
    #[error("label-based splitters require one label interval per row")]
    MissingLabels,
    #[error("hour-aligned blocks require a verified positive bar count per hour")]
    MissingHourlyGrid,
    #[error(transparent)]
    Validation(#[from] validation::Error),
}

impl From<SplitError> for Outcome {
    fn from(error: SplitError) -> Self {
        Self::Untestable {
            reason: error.to_string(),
        }
    }
}

impl NamedSplitter {
    pub fn resolve(id: &str, config: Option<Config>) -> Result<Self, SplitError> {
        match (id, config) {
            ("chronological_3_1_1_v1", None) => Ok(Self::Chronological311V1),
            ("blocks_index_v1", None) => Ok(Self::BlocksIndexV1),
            ("blocks_hour_aligned_v1", None) => Ok(Self::BlocksHourAlignedV1),
            ("purged_walk_forward", Some(config)) => Ok(Self::PurgedWalkForward(config)),
            ("cpcv", Some(config)) => Ok(Self::Cpcv(config)),
            _ => Err(SplitError::UnavailableSplitter(id.to_owned())),
        }
    }
}

impl Splitter for NamedSplitter {
    fn splitter_id(&self) -> &'static str {
        match self {
            Self::Chronological311V1 => "chronological_3_1_1_v1",
            Self::BlocksIndexV1 => "blocks_index_v1",
            Self::BlocksHourAlignedV1 => "blocks_hour_aligned_v1",
            Self::PurgedWalkForward(_) => "purged_walk_forward",
            Self::Cpcv(_) => "cpcv",
        }
    }

    fn version(&self) -> u32 {
        1
    }

    fn folds(
        &self,
        window: SplitWindow,
        labels: Option<&[Interval]>,
    ) -> Result<SplitPlan, SplitError> {
        let SplitWindow {
            rows,
            bars_per_hour,
        } = window;
        let folds = match *self {
            Self::Chronological311V1 => {
                let train_end = fifths(rows, 3);
                let validation_end = fifths(rows, 4);
                vec![Fold {
                    train: iter::once(0..train_end).collect(),
                    validate: iter::once(train_end..validation_end).collect(),
                    test: iter::once(validation_end..rows).collect(),
                }]
            }
            Self::BlocksIndexV1 => blocks(rows, 1),
            Self::BlocksHourAlignedV1 => blocks(
                rows,
                bars_per_hour
                    .filter(|&value| value > 0)
                    .ok_or(SplitError::MissingHourlyGrid)?,
            ),
            Self::PurgedWalkForward(config) | Self::Cpcv(config) => {
                let labels = labels
                    .filter(|labels| labels.len() == rows)
                    .ok_or(SplitError::MissingLabels)?;
                let plan = validation::plan(config, labels)?;
                let (splits, cpcv_path_count) = if matches!(self, Self::Cpcv(_)) {
                    (plan.cpcv, Some(plan.paths.len()))
                } else {
                    (plan.walk_forward, None)
                };
                return Ok(SplitPlan {
                    folds: splits.into_iter().map(validation_fold).collect(),
                    cpcv_path_count,
                    warning: cpcv_path_count.map(|_| "CPCV paths are not independent"),
                });
            }
        };
        Ok(SplitPlan {
            folds,
            cpcv_path_count: None,
            warning: None,
        })
    }
}

/// Equivalent to count * numerator / 5 for numerators from zero to five,
/// without overflowing the intermediate product.
fn fifths(count: usize, numerator: usize) -> usize {
    count / 5 * numerator + count % 5 * numerator / 5
}

fn blocks(rows: usize, unit: usize) -> Vec<Fold> {
    let bound = |index| fifths(rows / unit, index) * unit;
    (0..5)
        .map(|index| Fold {
            train: Vec::new(),
            validate: Vec::new(),
            test: iter::once(bound(index)..bound(index + 1)).collect(),
        })
        .collect()
}

fn validation_fold(split: Split) -> Fold {
    let mut train: Vec<Range<usize>> = Vec::new();
    for row in split.train {
        if let Some(last) = train.last_mut()
            && last.end == row
        {
            last.end += 1;
        } else {
            train.push(row..row + 1);
        }
    }
    Fold {
        train,
        validate: Vec::new(),
        test: split.test.into_iter().map(|block| block.rows).collect(),
    }
}

#[cfg(test)]
#[path = "splitter_test.rs"]
mod tests;
