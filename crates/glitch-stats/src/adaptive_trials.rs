//! Evaluate a predeclared census of adaptive probability learners on a synthetic fixture.
#![allow(clippy::disallowed_types)]

use std::{collections::BTreeSet, fmt::Display};

use serde::{Deserialize, Serialize};

use crate::{
    adaptive_replay::{Learner, Observation},
    adaptive_scoring,
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration<P> {
    pub scoring: adaptive_scoring::Config,
    pub trials: Vec<Trial<P>>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Trial<P> {
    pub id: String,
    /// Use a typed parameter schema that also rejects unknown fields.
    pub parameters: P,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report<P> {
    pub declaration: Declaration<P>,
    pub results: Vec<TrialRecord>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrialRecord {
    pub id: String,
    pub result: TrialResult,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrialResult {
    Scored {
        report: Box<adaptive_scoring::Report>,
    },
    InitializationFailed {
        reason: String,
    },
    ScoringFailed {
        reason: String,
    },
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum TrialError {
    #[error("declare at least one trial")]
    Empty,
    #[error("empty, untrimmed or duplicate trial ID at row {row}")]
    InvalidId { row: usize },
}

/// Validate the entire census before constructing a learner. Build fresh state
/// for each declared variant and run every variant against the same rows and
/// scoring configuration. The factory should use only the declared parameters.
/// Returned initialization and scoring errors each occupy their trial's slot.
pub fn run_synthetic<P, F, M, E>(
    declaration: Declaration<P>,
    rows: &[Observation<F, bool>],
    mut build: impl FnMut(&P) -> Result<M, E>,
) -> Result<Report<P>, TrialError>
where
    M: Learner<F, bool, Prediction = f64>,
    M::Error: Display,
    E: Display,
{
    if declaration.trials.is_empty() {
        return Err(TrialError::Empty);
    }
    let mut ids = BTreeSet::new();
    for (row, trial) in declaration.trials.iter().enumerate() {
        let id = trial.id.as_str();
        if id.is_empty() || id.trim() != id || !ids.insert(id) {
            return Err(TrialError::InvalidId { row });
        }
    }

    let results = declaration
        .trials
        .iter()
        .map(|trial| {
            let result = match build(&trial.parameters) {
                Ok(learner) => {
                    match adaptive_scoring::evaluate(&declaration.scoring, learner, rows) {
                        Ok(report) => TrialResult::Scored {
                            report: Box::new(report),
                        },
                        Err(error) => TrialResult::ScoringFailed {
                            reason: error.to_string(),
                        },
                    }
                }
                Err(error) => TrialResult::InitializationFailed {
                    reason: error.to_string(),
                },
            };
            TrialRecord {
                id: trial.id.clone(),
                result,
            }
        })
        .collect();

    Ok(Report {
        declaration,
        results,
    })
}
