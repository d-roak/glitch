//! One-step sensitivity checks on a complete, frozen Cartesian grid.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub name: String,
    pub values: Vec<i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GridPoint {
    pub trial_id: String,
    pub values: Vec<i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StabilityPlan {
    pub score_unit: String,
    pub axes: Vec<Axis>,
    pub points: Vec<GridPoint>,
    pub chosen_trial_id: String,
    pub tolerance: u64,
    pub catastrophic_below: i64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum GridScore {
    Measured { score: i64 },
    Failed {},
    Unavailable {},
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VetoReason {
    OutsideTolerance,
    Catastrophic,
    MissingScore,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Veto {
    pub trial_id: String,
    pub reason: VetoReason,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StabilityReport {
    pub plan: StabilityPlan,
    pub scores: Vec<GridScore>,
    pub neighbour_trial_ids: Vec<String>,
    pub vetoes: Vec<Veto>,
    pub passed: bool,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum StabilityError {
    #[error("axes require unique names and at least two strictly increasing values each")]
    InvalidAxes,
    #[error("the declaration must name a score unit and exactly one trial per grid point")]
    InvalidGrid,
    #[error("chosen trial is absent from the grid")]
    UnknownChoice,
    #[error("each grid point must have one outcome in declaration order")]
    MissingResults,
}

impl StabilityPlan {
    /// Validate the frozen declaration before scoring any grid points.
    pub fn validate(&self) -> Result<(), StabilityError> {
        self.index().map(|_| ())
    }

    fn index(&self) -> Result<BTreeMap<Vec<i64>, usize>, StabilityError> {
        let mut names = BTreeSet::new();
        if self.axes.is_empty()
            || self.axes.iter().any(|axis| {
                axis.name.trim().is_empty()
                    || !names.insert(&axis.name)
                    || axis.values.len() < 2
                    || !axis.values.is_sorted()
                    || axis
                        .values
                        .iter()
                        .zip(axis.values.iter().skip(1))
                        .any(|(a, b)| a == b)
            })
        {
            return Err(StabilityError::InvalidAxes);
        }
        let size = self
            .axes
            .iter()
            .try_fold(1_usize, |size, axis| size.checked_mul(axis.values.len()));
        if size != Some(self.points.len()) || self.score_unit.trim().is_empty() {
            return Err(StabilityError::InvalidGrid);
        }
        let mut ids = BTreeSet::new();
        let mut index = BTreeMap::new();
        for (position, point) in self.points.iter().enumerate() {
            if point.trial_id.trim().is_empty()
                || !ids.insert(&point.trial_id)
                || point.values.len() != self.axes.len()
                || self
                    .axes
                    .iter()
                    .zip(&point.values)
                    .any(|(axis, value)| axis.values.binary_search(value).is_err())
                || index.insert(point.values.clone(), position).is_some()
            {
                return Err(StabilityError::InvalidGrid);
            }
        }
        if !ids.contains(&self.chosen_trial_id) {
            return Err(StabilityError::UnknownChoice);
        }
        Ok(index)
    }
}

/// Scores are in declaration order and share a single unit. The tolerance is inclusive
/// and symmetric. A score strictly below the floor is catastrophic.
pub fn parameter_stability(
    plan: &StabilityPlan,
    scores: &[GridScore],
) -> Result<StabilityReport, StabilityError> {
    let index = plan.index()?;
    if scores.len() != plan.points.len() {
        return Err(StabilityError::MissingResults);
    }
    let (chosen, chosen_score) = plan
        .points
        .iter()
        .zip(scores)
        .find(|(point, _)| point.trial_id == plan.chosen_trial_id)
        .ok_or(StabilityError::UnknownChoice)?;
    let mut neighbour_trial_ids = Vec::new();
    let mut vetoes = Vec::new();
    let mut assess = |point: &GridPoint, score: GridScore| {
        let reason = match (score, chosen_score) {
            (GridScore::Failed {} | GridScore::Unavailable {}, _) => Some(VetoReason::MissingScore),
            (GridScore::Measured { score }, _) if score < plan.catastrophic_below => {
                Some(VetoReason::Catastrophic)
            }
            (GridScore::Measured { score }, GridScore::Measured { score: chosen })
                if score.abs_diff(*chosen) > plan.tolerance =>
            {
                Some(VetoReason::OutsideTolerance)
            }
            _ => None,
        };
        if let Some(reason) = reason {
            vetoes.push(Veto {
                trial_id: point.trial_id.clone(),
                reason,
            });
        }
    };
    assess(chosen, *chosen_score);
    for (dimension, (axis, value)) in plan.axes.iter().zip(&chosen.values).enumerate() {
        let position = axis
            .values
            .binary_search(value)
            .map_err(|_| StabilityError::InvalidGrid)?;
        for adjacent in [position.checked_sub(1), position.checked_add(1)]
            .into_iter()
            .flatten()
        {
            let Some(&next) = axis.values.get(adjacent) else {
                continue;
            };
            let mut values = chosen.values.clone();
            *values
                .get_mut(dimension)
                .ok_or(StabilityError::InvalidGrid)? = next;
            let position = *index.get(&values).ok_or(StabilityError::InvalidGrid)?;
            let point = plan
                .points
                .get(position)
                .ok_or(StabilityError::InvalidGrid)?;
            let score = *scores.get(position).ok_or(StabilityError::MissingResults)?;
            neighbour_trial_ids.push(point.trial_id.clone());
            assess(point, score);
        }
    }
    Ok(StabilityReport {
        plan: plan.clone(),
        scores: scores.to_vec(),
        neighbour_trial_ids,
        passed: vetoes.is_empty(),
        vetoes,
    })
}
