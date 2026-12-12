use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use glitch_canon::sha256_hex;
use glitch_stats::{
    permutation::{PermutationPlan, blocked_permutation},
    predictive_gate,
    stability::{StabilityPlan, parameter_stability},
};
use glitch_store::Registry;
use serde::{Deserialize, Serialize};

use crate::evidence::trials::{Event, TrialLedger};

use super::{StudyError, validate_evaluator_digest};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GuardStudy {
    pub evaluator_sha256: String,
    pub trials: Vec<GuardTrial>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GuardTrial {
    pub id: String,
    pub input_sha256: String,
    pub guard: Guard,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Guard {
    BlockedPermutation { plan: PermutationPlan, rows: usize },
    ParameterStability { plan: StabilityPlan },
    PairedPredictive { plan: predictive_gate::Plan },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum GuardOutcome {
    Passed { report_json: String },
    Rejected { report_json: String },
    Unavailable,
    Failed { reason: String },
}

#[derive(Serialize)]
pub struct GuardResult {
    pub trial_id: String,
    pub attempt: u32,
    pub outcome: GuardOutcome,
}

#[derive(Serialize)]
pub struct GuardRun {
    pub declaration_sha256: String,
    pub live_execution_eligible: bool,
    pub results: Vec<GuardResult>,
}

pub fn run_guard_study(
    path: &Path,
    declared_at_ms: i64,
    declaration_json: &[u8],
    inputs: &BTreeMap<String, Vec<u8>>,
    mut score_gain: impl FnMut(&str, &[u8], &[usize]) -> Option<i64>,
) -> Result<GuardRun, StudyError> {
    let study: GuardStudy = serde_json::from_slice(declaration_json)?;
    validate_evaluator_digest(&study.evaluator_sha256)?;
    let mut ids = BTreeSet::new();
    if study.trials.is_empty()
        || study
            .trials
            .iter()
            .any(|trial| trial.id.trim().is_empty() || !ids.insert(&trial.id))
    {
        return Err(StudyError::InvalidCells);
    }
    for trial in &study.trials {
        validate_evaluator_digest(&trial.input_sha256)
            .map_err(|_| StudyError::InvalidGuardInputDigest(trial.id.clone()))?;
    }
    if let Some(id) = inputs.keys().find(|id| !ids.contains(id)) {
        return Err(StudyError::UnknownGuardInput(id.clone()));
    }

    let declaration = serde_json::to_string(&study)?;
    let digest = glitch_canon::sha256_parts([
        b"glitch-guard-study-v1\0".as_slice(),
        declaration.as_bytes(),
    ]);
    let registry = Registry::open_rw(path)?;
    registry.with_writer_lock(|| {
        let history = TrialLedger::guard_events(&registry, &digest, &declaration, &ids)?;
        let append =
            |event| TrialLedger::append_guard_event(&registry, &digest, declared_at_ms, event);
        if history.is_none() {
            append(Event::GuardStudyDeclared {
                declaration_json: declaration,
            })?;
        }
        let mut history = history.unwrap_or_default();
        let mut results = Vec::new();
        for trial in &study.trials {
            let previous = history.remove(&trial.id).unwrap_or_default();
            if let Some(outcome) = previous.outcome {
                results.push(GuardResult {
                    trial_id: trial.id.clone(),
                    attempt: previous.attempt,
                    outcome,
                });
                continue;
            }

            let attempt = previous
                .attempt
                .checked_add(1)
                .ok_or_else(|| StudyError::AttemptOverflow(trial.id.clone()))?;
            if previous.running {
                append(Event::GuardAttemptAborted {
                    trial_id: trial.id.clone(),
                    attempt: previous.attempt,
                })?;
            }
            append(Event::GuardAttemptStarted {
                trial_id: trial.id.clone(),
                attempt,
            })?;
            let outcome = match inputs.get(&trial.id) {
                None => GuardOutcome::Unavailable,
                Some(data) if sha256_hex(data) != trial.input_sha256 => GuardOutcome::Failed {
                    reason: "input_sha256_mismatch".into(),
                },
                Some(data) => evaluate(&trial.guard, data, |order| {
                    score_gain(&trial.id, data, order)
                })
                .unwrap_or_else(|error| GuardOutcome::Failed {
                    reason: error.to_string(),
                }),
            };
            append(Event::GuardAttemptFinished {
                trial_id: trial.id.clone(),
                attempt,
                outcome: outcome.clone(),
            })?;
            results.push(GuardResult {
                trial_id: trial.id.clone(),
                attempt,
                outcome,
            });
        }
        Ok(GuardRun {
            declaration_sha256: digest,
            live_execution_eligible: false,
            results,
        })
    })
}

fn evaluate(
    guard: &Guard,
    data: &[u8],
    score_gain: impl FnMut(&[usize]) -> Option<i64>,
) -> Result<GuardOutcome, Box<dyn std::error::Error>> {
    let (passed, report_json) = match guard {
        Guard::BlockedPermutation { plan, rows } => {
            let report = blocked_permutation(plan, *rows, score_gain)?;
            (report.reject_null, serde_json::to_string(&report)?)
        }
        Guard::ParameterStability { plan } => {
            let scores: Vec<_> = serde_json::from_slice(data)?;
            let report = parameter_stability(plan, &scores)?;
            (report.passed, serde_json::to_string(&report)?)
        }
        Guard::PairedPredictive { plan } => {
            let rows: Vec<_> = serde_json::from_slice(data)?;
            let report = predictive_gate::evaluate(plan, &rows)?;
            (report.passed, serde_json::to_string(&report)?)
        }
    };
    Ok(if passed {
        GuardOutcome::Passed { report_json }
    } else {
        GuardOutcome::Rejected { report_json }
    })
}
