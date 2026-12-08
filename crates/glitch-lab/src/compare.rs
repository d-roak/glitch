//! Descriptive comparisons of archived results with an explicit sample count.

pub mod leaderboard;

use std::{cmp::Ordering, collections::BTreeSet};

use glitch_num::Dec;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ComparisonError {
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("study, metric, sample unit, and row IDs must be nonempty single-line text")]
    InvalidLabel,
    #[error("comparison must include at least one row")]
    Empty,
    #[error("duplicate row ID: {0}")]
    DuplicateId(String),
    #[error("row {0} has an invalid score or has a score with N = 0")]
    InvalidScore(String),
    #[error("unscored row {0} must include a note explaining why")]
    MissingNote(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    study: String,
    metric: String,
    sample_unit: String,
    rows: Vec<Row>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) n: u64,
    pub(crate) score: Option<String>,
    pub(crate) note: Option<String>,
}

#[derive(Serialize)]
pub struct Comparison {
    pub(crate) study: String,
    pub(crate) metric: String,
    pub(crate) sample_unit: String,
    pub(crate) rows: Vec<Row>,
    pub(crate) selection_adjustment: &'static str,
    live_eligible: bool,
}

impl Comparison {
    /// Read archived results for one study and metric. Higher scores rank first.
    /// Ties and unscored rows are ordered by ID. All supplied rows are retained.
    pub fn from_json(bytes: &[u8]) -> Result<Self, ComparisonError> {
        let input: Input = serde_json::from_slice(bytes)?;
        if input.rows.is_empty() {
            return Err(ComparisonError::Empty);
        }
        if [&input.study, &input.metric, &input.sample_unit]
            .into_iter()
            .any(|label| !valid_label(label))
        {
            return Err(ComparisonError::InvalidLabel);
        }

        let mut ids = BTreeSet::new();
        let mut ranked = Vec::with_capacity(input.rows.len());
        for row in input.rows {
            if !valid_label(&row.id) {
                return Err(ComparisonError::InvalidLabel);
            }
            if !ids.insert(row.id.clone()) {
                return Err(ComparisonError::DuplicateId(row.id));
            }
            let score = match &row.score {
                Some(score) if row.n > 0 => Some(
                    Dec::parse(score).map_err(|_| ComparisonError::InvalidScore(row.id.clone()))?,
                ),
                Some(_) => return Err(ComparisonError::InvalidScore(row.id)),
                None if row
                    .note
                    .as_deref()
                    .is_none_or(|note| note.trim().is_empty()) =>
                {
                    return Err(ComparisonError::MissingNote(row.id));
                }
                None => None,
            };
            ranked.push((score, row));
        }
        ranked.sort_by(|(left_score, left), (right_score, right)| {
            match (left_score, right_score) {
                (Some(left), Some(right)) => right.compare(left),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
            .then_with(|| left.id.cmp(&right.id))
        });
        Ok(Self {
            study: input.study,
            metric: input.metric,
            sample_unit: input.sample_unit,
            rows: ranked.into_iter().map(|(_, row)| row).collect(),
            selection_adjustment: "unadjusted",
            live_eligible: false,
        })
    }
}

fn valid_label(label: &str) -> bool {
    !label.trim().is_empty() && !label.chars().any(char::is_control)
}
