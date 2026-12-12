use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Observation<F, L> {
    pub decision_ms: i64,
    pub feature: F,
    pub released: Option<Released<L>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Released<L> {
    pub at_ms: i64,
    pub outcome: L,
}

pub trait Learner<F, L> {
    type Prediction;
    type Error;

    fn predict(&self, feature: &F) -> Result<Self::Prediction, Self::Error>;
    fn update(&mut self, feature: &F, outcome: &L) -> Result<(), Self::Error>;
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error<E> {
    #[error("invalid decision or label availability time at row {row}")]
    Chronology { row: usize },
    #[error("prediction failed at row {row}: {error}")]
    Prediction { row: usize, error: E },
    #[error("label update failed at row {row}: {error}")]
    Update { row: usize, error: E },
}

pub fn replay<F, L, M: Learner<F, L>>(
    learner: M,
    rows: &[Observation<F, L>],
) -> Result<Vec<M::Prediction>, Error<M::Error>> {
    replay_rows(learner, rows.iter())
}

pub(crate) fn replay_rows<'a, F: 'a, L: 'a, M: Learner<F, L>>(
    mut learner: M,
    rows: impl ExactSizeIterator<Item = &'a Observation<F, L>> + Clone,
) -> Result<Vec<M::Prediction>, Error<M::Error>> {
    let mut releases = Vec::new();
    let mut previous_decision = 0;
    for (row, observation) in rows.clone().enumerate() {
        let decision_ms = observation.decision_ms;
        if decision_ms < previous_decision {
            return Err(Error::Chronology { row });
        }
        previous_decision = decision_ms;

        if let Some(released) = &observation.released {
            if released.at_ms <= decision_ms {
                return Err(Error::Chronology { row });
            }
            releases.push((released.at_ms, row, &observation.feature, &released.outcome));
        }
    }

    releases.sort_unstable_by_key(|&(at_ms, row, _, _)| (at_ms, row));
    let mut pending = releases.into_iter().peekable();
    let mut predictions = Vec::with_capacity(rows.len());
    for (row, observation) in rows.enumerate() {
        while let Some((_, source, feature, outcome)) =
            pending.next_if(|&(at_ms, _, _, _)| at_ms < observation.decision_ms)
        {
            learner
                .update(feature, outcome)
                .map_err(|error| Error::Update { row: source, error })?;
        }
        predictions.push(
            learner
                .predict(&observation.feature)
                .map_err(|error| Error::Prediction { row, error })?,
        );
    }
    Ok(predictions)
}
