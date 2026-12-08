//! Score offline binary forecasts against labels available at a fixed cutoff.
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

/// A probability and when its quoted value became available to the forecast.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KnownProbability {
    pub value: f64,
    pub known_at_ms: i64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MarketBaselines {
    pub mid: KnownProbability,
    pub ask: KnownProbability,
}

/// An archived decision whose settlement and outcome availability are separate.
/// For a proxy, settlement is the end of the declared proxy payoff interval.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedRow<F> {
    pub observation: Observation<F, bool>,
    pub settles_at_ms: i64,
    pub label_source: LabelSource,
    pub market: Option<MarketBaselines>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error<E> {
    #[error("cutoff must be positive")]
    Cutoff,
    #[error("decision at or after the cutoff at row {row}")]
    DecisionAtOrAfterCutoff { row: usize },
    #[error("invalid settlement or label availability time at row {row}")]
    SettlementChronology { row: usize },
    #[error("missing, invalid or late market baseline at row {row}")]
    MarketBaseline { row: usize },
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
    let rows = rows.iter().map(|observation| ScoreRow {
        observation,
        archived_settlement_ms: None,
        market: None,
    });
    evaluate_rows(config, LabelSource::Synthetic, learner, rows)
}

/// Score archived outcomes using observed availability for replay and cutoff.
/// The caller verifies the exact contract, payoff source and archived timestamps.
/// Polymarket settlement rows require point-in-time midpoint and ask probabilities.
pub fn evaluate_archived<F, M: Learner<F, bool, Prediction = f64>>(
    config: &Config,
    label_source: LabelSource,
    learner: M,
    rows: &[ArchivedRow<F>],
) -> Result<Report, Error<M::Error>> {
    if label_source == LabelSource::Synthetic {
        return Err(ScoreError::LabelSource.into());
    }
    for (row, archived) in rows.iter().enumerate() {
        if archived.label_source != label_source {
            return Err(ScoreError::LabelSource.into());
        }
        let decision_ms = archived.observation.decision_ms;
        if archived.settles_at_ms <= decision_ms
            || archived
                .observation
                .released
                .as_ref()
                .is_some_and(|label| label.at_ms < archived.settles_at_ms)
        {
            return Err(Error::SettlementChronology { row });
        }
        let valid_market =
            archived
                .market
                .map_or(label_source == LabelSource::HyperliquidProxy, |market| {
                    [market.mid, market.ask].into_iter().all(|quote| {
                        (0..=decision_ms).contains(&quote.known_at_ms)
                            && scoring::probability(quote.value).is_ok()
                    })
                });
        if !valid_market {
            return Err(Error::MarketBaseline { row });
        }
    }

    let rows = rows.iter().map(|archived| ScoreRow {
        observation: &archived.observation,
        archived_settlement_ms: Some(archived.settles_at_ms),
        market: archived.market,
    });
    evaluate_rows(config, label_source, learner, rows)
}

struct ScoreRow<'a, F> {
    observation: &'a Observation<F, bool>,
    archived_settlement_ms: Option<i64>,
    market: Option<MarketBaselines>,
}

fn evaluate_rows<'a, F: 'a, M: Learner<F, bool, Prediction = f64>>(
    config: &Config,
    label_source: LabelSource,
    learner: M,
    rows: impl ExactSizeIterator<Item = ScoreRow<'a, F>> + Clone,
) -> Result<Report, Error<M::Error>> {
    if config.cutoff_ms <= 0 {
        return Err(Error::Cutoff);
    }
    if let Some(row) = rows
        .clone()
        .position(|row| row.observation.decision_ms >= config.cutoff_ms)
    {
        return Err(Error::DecisionAtOrAfterCutoff { row });
    }

    let predictions =
        adaptive_replay::replay_rows(learner, rows.clone().map(|row| row.observation))?;
    let mut unresolved = 0;
    let mut released_at_or_after_cutoff = 0;
    let mut scored = Vec::new();
    for (row, (input, model)) in rows.zip(predictions).enumerate() {
        let observation = input.observation;
        scoring::probability(model).map_err(|_| Error::Probability { row })?;
        match &observation.released {
            None => unresolved += 1,
            Some(label) if label.at_ms >= config.cutoff_ms => released_at_or_after_cutoff += 1,
            Some(label) => scored.push(scoring::Row {
                label_source,
                forecast_at_ms: observation.decision_ms,
                settles_at_ms: input.archived_settlement_ms.unwrap_or(label.at_ms),
                outcome: label.outcome,
                model,
                market_mid: input.market.map(|market| market.mid.value),
                market_ask: input.market.map(|market| market.ask.value),
                normal_scenario: None,
            }),
        }
    }

    let scoring = scoring::evaluate(
        &scoring::Config {
            label_source,
            base_rate: config.base_rate,
            base_rate_known_at_ms: config.base_rate_known_at_ms,
            bins: config.bins,
        },
        &scoring::Dataset {
            label_source,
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
