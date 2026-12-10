//! Evaluate predeclared adaptive probability learners on synthetic or archived rows.
#![allow(clippy::disallowed_types)]

use std::{collections::BTreeSet, fmt::Display};

use serde::{Deserialize, Serialize};

use crate::{
    adaptive_replay::{Learner, Observation},
    adaptive_scoring::{self, ArchivedRow},
    scoring::LabelSource,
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
pub struct ArchivedDeclaration<P> {
    pub label_source: LabelSource,
    pub census: Declaration<P>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedReport<P> {
    pub declaration: ArchivedDeclaration<P>,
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

impl<P> Declaration<P> {
    /// Require at least one trial with unique, nonempty, trimmed IDs.
    pub fn validate(&self) -> Result<(), TrialError> {
        if self.trials.is_empty() {
            return Err(TrialError::Empty);
        }
        let mut ids = BTreeSet::new();
        for (row, trial) in self.trials.iter().enumerate() {
            let id = trial.id.as_str();
            if id.is_empty() || id.trim() != id || !ids.insert(id) {
                return Err(TrialError::InvalidId { row });
            }
        }

        Ok(())
    }
}

/// Validate the entire census before constructing a learner. Build fresh state
/// for each declared variant and run every variant against the same rows and
/// scoring configuration. The factory should use only the declared parameters.
/// Returned initialization and scoring errors each occupy their trial's slot.
pub fn run_synthetic<P, F, M, E>(
    declaration: Declaration<P>,
    rows: &[Observation<F, bool>],
    build: impl FnMut(&P) -> Result<M, E>,
) -> Result<Report<P>, TrialError>
where
    M: Learner<F, bool, Prediction = f64>,
    M::Error: Display,
    E: Display,
{
    let results = run_trials(&declaration, build, |config, learner| {
        adaptive_scoring::evaluate(config, learner, rows)
    })?;
    Ok(Report {
        declaration,
        results,
    })
}

/// Evaluate each declared variant against the same archive and label source.
/// The caller verifies the archive's provenance, payoff rules and timestamps.
/// Keep the declared source in the report even if every variant fails.
pub fn run_archived<P, F, M, E>(
    declaration: ArchivedDeclaration<P>,
    rows: &[ArchivedRow<F>],
    build: impl FnMut(&P) -> Result<M, E>,
) -> Result<ArchivedReport<P>, TrialError>
where
    M: Learner<F, bool, Prediction = f64>,
    M::Error: Display,
    E: Display,
{
    let results = run_trials(&declaration.census, build, |config, learner| {
        adaptive_scoring::evaluate_archived(config, declaration.label_source, learner, rows)
    })?;
    Ok(ArchivedReport {
        declaration,
        results,
    })
}

fn run_trials<P, M, E: Display, S: Display>(
    declaration: &Declaration<P>,
    mut build: impl FnMut(&P) -> Result<M, E>,
    mut score: impl FnMut(&adaptive_scoring::Config, M) -> Result<adaptive_scoring::Report, S>,
) -> Result<Vec<TrialRecord>, TrialError> {
    declaration.validate()?;

    Ok(declaration
        .trials
        .iter()
        .map(|trial| {
            let result = match build(&trial.parameters) {
                Ok(learner) => match score(&declaration.scoring, learner) {
                    Ok(report) => TrialResult::Scored {
                        report: Box::new(report),
                    },
                    Err(error) => TrialResult::ScoringFailed {
                        reason: error.to_string(),
                    },
                },
                Err(error) => TrialResult::InitializationFailed {
                    reason: error.to_string(),
                },
            };
            TrialRecord {
                id: trial.id.clone(),
                result,
            }
        })
        .collect())
}
