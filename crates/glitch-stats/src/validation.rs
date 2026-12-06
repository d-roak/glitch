//! Deterministic research splits over closed label-information intervals.

use serde::{Deserialize, Serialize};
use std::ops::Range;

const MAX_ROW_VISITS: usize = 10_000_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub groups: usize,
    pub test_groups: usize,
    pub initial_train_groups: usize,
    pub embargo_ms: u64,
    pub max_label_horizon_ms: u64,
}

impl Config {
    pub fn validate(self) -> Result<(), Error> {
        if self.test_groups == 0
            || self.test_groups >= self.groups
            || self.initial_train_groups == 0
            || self.initial_train_groups >= self.groups
            || self.embargo_ms == 0
            || self.embargo_ms < self.max_label_horizon_ms
        {
            return Err(Error::Config);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Interval {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("invalid split configuration")]
    Config,
    #[error("each group requires at least one label")]
    TooFewLabels,
    #[error("label {0} is unsorted or outside the declared horizon")]
    InvalidLabel(usize),
    #[error("label end plus embargo does not fit in a timestamp")]
    EmbargoOverflow,
    #[error("split plan exceeds the row visit budget")]
    PlanTooLarge,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Block {
    pub group: usize,
    pub rows: Range<usize>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Split {
    /// May be empty. Evaluators should record such splits as untestable.
    pub train: Vec<usize>,
    pub test: Vec<Block>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Plan {
    pub walk_forward: Vec<Split>,
    pub cpcv: Vec<Split>,
    /// Each path lists one CPCV split index per chronological test group.
    /// Paths share source data and are statistically dependent.
    pub paths: Vec<Vec<usize>>,
}

/// Produce expanding walk-forward and lexicographic CPCV splits on the same groups.
/// Labels must be sorted by start time. Input order breaks ties.
#[allow(clippy::indexing_slicing)] // Group and row offsets are constructed from validated lengths.
pub fn plan(config: Config, labels: &[Interval]) -> Result<Plan, Error> {
    config.validate()?;
    let Config {
        groups,
        test_groups,
        initial_train_groups,
        embargo_ms,
        max_label_horizon_ms,
    } = config;
    if labels.len() < groups {
        return Err(Error::TooFewLabels);
    }
    let budget = MAX_ROW_VISITS / labels.len();
    let split_count = combinations_count(groups, test_groups, budget)?;
    if split_count + groups - initial_train_groups > budget {
        return Err(Error::PlanTooLarge);
    }

    for (row, label) in labels.iter().enumerate() {
        let duration = label.end_ms.checked_sub(label.start_ms);
        if duration.is_none_or(|value| value > max_label_horizon_ms)
            || (row > 0 && labels[row - 1].start_ms > label.start_ms)
        {
            return Err(Error::InvalidLabel(row));
        }
    }

    let width = labels.len() / groups;
    let blocks: Vec<_> = (0..groups)
        .map(|group| Block {
            group,
            rows: group * width..if group + 1 == groups {
                labels.len()
            } else {
                (group + 1) * width
            },
        })
        .collect();
    let exclusions = blocks
        .iter()
        .map(|block| {
            let mut merged: Vec<Interval> = Vec::new();
            for &label in &labels[block.rows.clone()] {
                if let Some(last) = merged.last_mut()
                    && label.start_ms <= last.end_ms
                {
                    last.end_ms = last.end_ms.max(label.end_ms);
                } else {
                    merged.push(label);
                }
            }
            // The embargo begins at the maximum end in the block. That
            // endpoint belongs to the final merged interval, so extending it
            // preserves both the union and the ordering of interval starts.
            let last = merged.last_mut().ok_or(Error::TooFewLabels)?;
            last.end_ms = last
                .end_ms
                .checked_add(embargo_ms)
                .ok_or(Error::EmbargoOverflow)?;
            Ok(merged)
        })
        .collect::<Result<Vec<_>, Error>>()?;

    let walk_forward = blocks[initial_train_groups..]
        .iter()
        .map(|block| split(labels, vec![block.clone()], &exclusions, block.rows.start))
        .collect();

    let mut cpcv = Vec::with_capacity(split_count);
    let mut splits_by_group = vec![Vec::new(); groups];
    let mut held_out: Vec<_> = (0..test_groups).collect();
    loop {
        for &group in &held_out {
            splits_by_group[group].push(cpcv.len());
        }
        let test = held_out
            .iter()
            .map(|&group| blocks[group].clone())
            .collect();
        cpcv.push(split(labels, test, &exclusions, labels.len()));

        let next = held_out
            .iter()
            .enumerate()
            .rposition(|(slot, &group)| group < groups - test_groups + slot);
        let Some(slot) = next else { break };
        let first = held_out[slot] + 1;
        for (offset, group) in held_out[slot..].iter_mut().enumerate() {
            *group = first + offset;
        }
    }
    // Every group occurs in C(N-1, k-1) splits. Use its nth occurrence in path n.
    let paths = (0..split_count * test_groups / groups)
        .map(|path| splits_by_group.iter().map(|splits| splits[path]).collect())
        .collect();
    Ok(Plan {
        walk_forward,
        cpcv,
        paths,
    })
}

fn combinations_count(groups: usize, test_groups: usize, budget: usize) -> Result<usize, Error> {
    let width = test_groups.min(groups - test_groups);
    let mut count = 1_u128;
    for step in 1..=width {
        count = count * (groups - width + step) as u128 / step as u128;
        if count > budget as u128 {
            return Err(Error::PlanTooLarge);
        }
    }
    usize::try_from(count).map_err(|_| Error::PlanTooLarge)
}

#[allow(clippy::indexing_slicing)] // All block ranges and IDs come from plan.
fn split(
    labels: &[Interval],
    test: Vec<Block>,
    exclusions: &[Vec<Interval>],
    limit: usize,
) -> Split {
    // Test blocks are in group order, so interval starts stay sorted across
    // blocks even when a block's embargo overlaps the next block.
    let mut excluded = test
        .iter()
        .flat_map(|block| &exclusions[block.group])
        .peekable();
    let train = labels[..limit]
        .iter()
        .enumerate()
        .filter_map(|(row, label)| {
            // A past interval cannot intersect any later label. The first
            // remaining interval is also the earliest-starting candidate.
            while excluded
                .next_if(|interval| interval.end_ms < label.start_ms)
                .is_some()
            {}
            excluded
                .peek()
                .is_none_or(|interval| label.end_ms < interval.start_ms)
                .then_some(row)
        })
        .collect();
    Split { train, test }
}
