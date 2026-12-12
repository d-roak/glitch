use glitch_data::tick::order_flow::{OrderFlow, TradeFlow};
use glitch_stats::{
    integrated_ofi::{self, IntegratedOfi, Observation},
    order_flow_challenger::{self, Feature},
};

use crate::{
    splitter::Fold,
    study::{Cell, FeatureKind, StudyDeclaration, StudyError},
};

#[derive(Clone, Copy, Debug)]
pub struct OrderFlowInput<'a> {
    pub decision_ms: u64,
    pub bbo: Option<&'a OrderFlow<1>>,
    pub trades: Option<&'a TradeFlow>,
    pub fast_book: Option<&'a OrderFlow<5>>,
}

#[derive(Debug, thiserror::Error)]
pub enum OrderFlowFeatureError {
    #[error("feature preparation requires a declared order-flow cell")]
    UndeclaredCell,
    #[error("feature inputs must match every frozen decision in archive order")]
    ScheduleMismatch,
    #[error(transparent)]
    Study(#[from] StudyError),
}

#[derive(Debug, thiserror::Error)]
pub enum OrderFlowRowError {
    #[error(transparent)]
    Flow(#[from] order_flow_challenger::Error),
    #[error(transparent)]
    Projection(#[from] integrated_ofi::Error),
}

type FeatureSlot = Result<Option<Feature>, OrderFlowRowError>;

#[derive(Debug)]
pub struct OrderFlowFoldFeatures {
    pub fold: Fold,
    pub features: Result<Vec<FeatureSlot>, integrated_ofi::Error>,
}

impl OrderFlowFoldFeatures {
    pub fn test_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.fold.test.iter().cloned().flatten()
    }
}

impl StudyDeclaration {
    pub fn order_flow_features(
        &self,
        cell: &Cell,
        inputs: &[OrderFlowInput<'_>],
    ) -> Result<Vec<OrderFlowFoldFeatures>, OrderFlowFeatureError> {
        let (kind, _) = self
            .order_flow_variant(cell)
            .ok_or(OrderFlowFeatureError::UndeclaredCell)?;
        let study = self
            .order_flow()
            .ok_or(OrderFlowFeatureError::UndeclaredCell)?;
        let decisions = study
            .archives
            .iter()
            .flat_map(|archive| &archive.decision_ms);
        if !decisions
            .copied()
            .eq(inputs.iter().map(|row| row.decision_ms))
        {
            return Err(OrderFlowFeatureError::ScheduleMismatch);
        }

        Ok(self
            .order_flow_split_plan()?
            .folds
            .into_iter()
            .map(|fold| OrderFlowFoldFeatures {
                features: prepare_fold(kind, &fold, inputs),
                fold,
            })
            .collect())
    }
}

impl<'a> OrderFlowInput<'a> {
    fn observation(&self) -> Option<Observation<'a>> {
        Some(Observation {
            decision_ms: self.decision_ms,
            flow: self.fast_book?,
        })
    }
}

#[allow(clippy::indexing_slicing)]
fn prepare_fold(
    kind: FeatureKind,
    fold: &Fold,
    inputs: &[OrderFlowInput<'_>],
) -> Result<Vec<FeatureSlot>, integrated_ofi::Error> {
    let test = fold
        .test
        .iter()
        .cloned()
        .flatten()
        .map(|index| &inputs[index]);
    match kind {
        FeatureKind::BboOfi => Ok(test
            .map(|row| Ok(row.bbo.map(Feature::from_bbo).transpose()?))
            .collect()),
        FeatureKind::TradeFlow => Ok(test
            .map(|row| Ok(row.trades.map(Feature::from_trades).transpose()?.flatten()))
            .collect()),
        FeatureKind::IntegratedOfi => {
            let train: Vec<_> = fold
                .train
                .iter()
                .cloned()
                .flatten()
                .filter_map(|index| inputs[index].observation())
                .collect();
            let boundary = inputs[fold.test[0].start].decision_ms;
            let fit = IntegratedOfi::fit(&train, boundary)?;
            Ok(test
                .map(|row| {
                    let projection = row
                        .observation()
                        .map(|value| fit.project(value))
                        .transpose()?;
                    Ok(projection.map(|value| Feature {
                        value: value.value,
                        approximate: value.approximate,
                    }))
                })
                .collect())
        }
    }
}
