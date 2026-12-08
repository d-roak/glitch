#![allow(
    clippy::unwrap_used,
    clippy::float_arithmetic,
    clippy::disallowed_types
)]

use std::convert::Infallible;

use glitch_stats::{
    adaptive_replay::{Learner, Observation, Released},
    adaptive_scoring::{Config, Error, evaluate},
    scoring::ScoreError,
};

struct LastLabel(f64);

impl Learner<(), bool> for LastLabel {
    type Prediction = f64;
    type Error = Infallible;

    fn predict(&self, _: &()) -> Result<f64, Infallible> {
        Ok(self.0)
    }

    fn update(&mut self, _: &(), outcome: &bool) -> Result<(), Infallible> {
        self.0 = if *outcome { 0.75 } else { 0.25 };
        Ok(())
    }
}

fn row(decision_ms: i64, release: Option<(i64, bool)>) -> Observation<(), bool> {
    Observation {
        decision_ms,
        feature: (),
        released: release.map(|(at_ms, outcome)| Released { at_ms, outcome }),
    }
}

fn config() -> Config {
    Config {
        cutoff_ms: 10,
        base_rate: 0.5,
        base_rate_known_at_ms: 0,
        bins: 2,
    }
}

#[test]
fn scores_saved_predictions_for_their_own_released_labels() {
    let rows = [
        row(1, Some((4, true))),
        row(2, Some((3, false))),
        row(3, None),
        row(4, Some((9, true))),
        row(5, Some((10, false))),
        row(6, Some((8, true))),
        row(7, Some((11, false))),
    ];
    let report = evaluate(&config(), LastLabel(0.5), &rows).unwrap();
    // Row 4's decision sees the false label released at 3, but not the true
    // label released at 4. Row 6's decision sees the release at 4.
    assert_eq!(report.scoring.row_count, 4);
    assert_eq!(report.unresolved, 1);
    assert_eq!(report.released_at_or_after_cutoff, 2);
    assert_eq!(
        report.scoring.model.brier,
        (0.25 + 0.25 + 0.5625 + 0.0625) / 4.0
    );
    assert_eq!(report.scoring.baselines.half.brier, 0.25);
}

#[test]
fn rejects_empty_scoring_cohorts_and_decisions_at_cutoff() {
    assert!(matches!(
        evaluate(&config(), LastLabel(0.5), &[row(1, Some((10, true)))]),
        Err(Error::Scoring(ScoreError::Empty))
    ));
    assert!(matches!(
        evaluate(&config(), LastLabel(0.5), &[row(10, None)]),
        Err(Error::DecisionAtOrAfterCutoff { row: 0 })
    ));
}

#[test]
fn rejects_invalid_predictions_even_on_unresolved_rows() {
    assert!(matches!(
        evaluate(&config(), LastLabel(f64::NAN), &[row(1, None)]),
        Err(Error::Probability { row: 0 })
    ));
}

#[test]
fn schemas_reject_unknown_fields() {
    let mut declared = serde_json::to_value(config()).unwrap();
    declared
        .as_object_mut()
        .unwrap()
        .insert("future".into(), true.into());
    assert!(serde_json::from_value::<Config>(declared).is_err());
    let report = evaluate(&config(), LastLabel(0.5), &[row(1, Some((2, true)))]).unwrap();
    let mut actual = serde_json::to_value(report).unwrap();
    actual
        .as_object_mut()
        .unwrap()
        .insert("future".into(), true.into());
    assert!(serde_json::from_value::<glitch_stats::adaptive_scoring::Report>(actual).is_err());
}

mod archived {
    use super::*;
    use glitch_stats::{
        adaptive_scoring::{ArchivedRow, KnownProbability, MarketBaselines, evaluate_archived},
        scoring::LabelSource,
    };

    fn archived_row(
        decision: i64,
        settlement: i64,
        release: Option<(i64, bool)>,
    ) -> ArchivedRow<()> {
        ArchivedRow {
            observation: row(decision, release),
            settles_at_ms: settlement,
            label_source: LabelSource::PolymarketSettlement,
            market: Some(MarketBaselines {
                mid: KnownProbability {
                    value: 0.5,
                    known_at_ms: decision - 1,
                },
                ask: KnownProbability {
                    value: 0.6,
                    known_at_ms: decision,
                },
            }),
        }
    }

    #[test]
    fn actual_release_controls_training_and_cutoff_even_after_settlement() {
        let rows = [
            archived_row(1, 2, Some((4, true))),
            archived_row(3, 5, Some((6, true))),
            archived_row(4, 5, Some((7, true))),
            archived_row(5, 6, Some((8, true))),
            archived_row(6, 8, Some((10, false))),
            archived_row(7, 9, None),
        ];
        let report = evaluate_archived(
            &config(),
            LabelSource::PolymarketSettlement,
            LastLabel(0.5),
            &rows,
        )
        .unwrap();
        assert_eq!(
            report.scoring.label_source,
            LabelSource::PolymarketSettlement
        );
        assert_eq!(report.scoring.row_count, 4);
        assert_eq!(report.scoring.model.brier, (3.0 * 0.25 + 0.0625) / 4.0);
        assert_eq!(report.scoring.baselines.market_mid.unwrap().brier, 0.25);
        assert_eq!(report.released_at_or_after_cutoff, 1);
        assert_eq!(report.unresolved, 1);
    }

    #[test]
    fn rejects_inconsistent_archives_before_replay() {
        let evaluate = |row| {
            evaluate_archived(
                &config(),
                LabelSource::PolymarketSettlement,
                LastLabel(f64::NAN),
                &[row],
            )
        };
        assert!(matches!(
            evaluate(archived_row(1, 4, Some((3, true)))),
            Err(Error::SettlementChronology { row: 0 })
        ));
        assert!(matches!(
            evaluate(archived_row(2, 2, None)),
            Err(Error::SettlementChronology { row: 0 })
        ));
        let mut archive = archived_row(1, 3, None);
        archive.market.as_mut().unwrap().ask.known_at_ms = 2;
        assert!(matches!(
            evaluate(archive),
            Err(Error::MarketBaseline { row: 0 })
        ));
        let mut archive = archived_row(1, 3, None);
        archive.label_source = LabelSource::HyperliquidProxy;
        assert!(matches!(
            evaluate(archive),
            Err(Error::Scoring(ScoreError::LabelSource))
        ));
        let mut archive = archived_row(1, 3, Some((3, true)));
        archive.market = None;
        assert!(matches!(
            evaluate(archive),
            Err(Error::MarketBaseline { row: 0 })
        ));
    }

    #[test]
    fn archive_rejects_unknown_fields_at_each_timing_boundary() {
        let archive = serde_json::to_value(archived_row(1, 3, Some((4, true)))).unwrap();
        for path in [
            "",
            "/observation",
            "/observation/released",
            "/market",
            "/market/mid",
        ] {
            let mut changed = archive.clone();
            changed
                .pointer_mut(path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert("unexpected".into(), true.into());
            assert!(serde_json::from_value::<ArchivedRow<()>>(changed).is_err());
        }
    }

    #[test]
    fn proxy_source_survives_scoring_without_market_baselines() {
        let mut archive = archived_row(1, 3, Some((3, true)));
        archive.label_source = LabelSource::HyperliquidProxy;
        archive.market = None;
        let report = evaluate_archived(
            &config(),
            LabelSource::HyperliquidProxy,
            LastLabel(0.5),
            &[archive],
        )
        .unwrap();
        assert_eq!(report.scoring.label_source, LabelSource::HyperliquidProxy);
        assert!(report.scoring.baselines.market_mid.is_none());
    }
}
