//! Score offline binary forecasts against synthetic labels available at a fixed cutoff.
#![allow(clippy::disallowed_types)]

use serde::{Deserialize, Serialize};

use crate::{
    adaptive_replay::{self, Learner, Observation},
    scoring::{self, LabelSource, ScoreError},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Exclusive Unix millisecond cutoff for decisions and scoreable releases.
    pub cutoff_ms: i64,
    pub base_rate: f64,
    pub base_rate_known_at_ms: i64,
    pub bins: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub cutoff_ms: i64,
    pub unresolved: usize,
    pub released_at_or_after_cutoff: usize,
    pub scoring: scoring::Report,
}

#[derive(Debug, thiserror::Error)]
pub enum Error<E> {
    #[error("cutoff must be positive")]
    Cutoff,
    #[error("decision at or after the cutoff at row {row}")]
    DecisionAtOrAfterCutoff { row: usize },
    #[error(transparent)]
    Replay(#[from] adaptive_replay::Error<E>),
    #[error("invalid forecast probability at row {row}")]
    Probability { row: usize },
    #[error(transparent)]
    Scoring(#[from] ScoreError),
}

/// Replay every decision and join each saved forecast to its own synthetic label.
/// Only releases strictly before the cutoff enter the scoring cohort. The replay
/// uses its stricter per-decision bound for training. In the synthetic fixture,
/// release time serves as the scorer's settlement timestamp.
pub fn evaluate<F, M: Learner<F, bool, Prediction = f64>>(
    config: &Config,
    learner: M,
    rows: &[Observation<F, bool>],
) -> Result<Report, Error<M::Error>> {
    if config.cutoff_ms <= 0 {
        return Err(Error::Cutoff);
    }
    if let Some(row) = rows
        .iter()
        .position(|row| row.decision_ms >= config.cutoff_ms)
    {
        return Err(Error::DecisionAtOrAfterCutoff { row });
    }

    let predictions = adaptive_replay::replay(learner, rows)?;
    let mut unresolved = 0;
    let mut released_at_or_after_cutoff = 0;
    let mut scored = Vec::new();
    for (row, (observation, model)) in rows.iter().zip(predictions).enumerate() {
        scoring::probability(model).map_err(|_| Error::Probability { row })?;
        match &observation.released {
            None => unresolved += 1,
            Some(label) if label.at_ms >= config.cutoff_ms => released_at_or_after_cutoff += 1,
            Some(label) => scored.push(scoring::Row {
                label_source: LabelSource::Synthetic,
                forecast_at_ms: observation.decision_ms,
                settles_at_ms: label.at_ms,
                outcome: label.outcome,
                model,
                market_mid: None,
                market_ask: None,
                normal_scenario: None,
            }),
        }
    }

    let scoring = scoring::evaluate(
        &scoring::Config {
            label_source: LabelSource::Synthetic,
            base_rate: config.base_rate,
            base_rate_known_at_ms: config.base_rate_known_at_ms,
            bins: config.bins,
        },
        &scoring::Dataset {
            label_source: LabelSource::Synthetic,
            rows: scored,
        },
    )?;
    Ok(Report {
        cutoff_ms: config.cutoff_ms,
        unresolved,
        released_at_or_after_cutoff,
        scoring,
    })
}
