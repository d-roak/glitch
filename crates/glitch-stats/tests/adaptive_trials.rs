#![allow(clippy::unwrap_used, clippy::disallowed_types)]

use std::convert::Infallible;

use glitch_stats::{
    adaptive_replay::{Learner, Observation, Released},
    adaptive_trials::{Declaration, TrialError, TrialResult, run_synthetic},
    scoring::LabelSource,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Parameters {
    quarter_units: u8,
}

struct Constant(f64);

impl Learner<(), bool> for Constant {
    type Prediction = f64;
    type Error = Infallible;

    fn predict(&self, _: &()) -> Result<f64, Infallible> {
        Ok(self.0)
    }

    fn update(&mut self, _: &(), _: &bool) -> Result<(), Infallible> {
        Ok(())
    }
}

fn declaration() -> serde_json::Value {
    serde_json::json!({
        "scoring": {"cutoff_ms": 3, "base_rate": 0.5, "base_rate_known_at_ms": 0, "bins": 2},
        "trials": [
            {"id": "missing", "parameters": {"quarter_units": 0}},
            {"id": "invalid", "parameters": {"quarter_units": 5}},
            {"id": "valid", "parameters": {"quarter_units": 1}}
        ]
    })
}

fn build(parameters: &Parameters) -> Result<Constant, &'static str> {
    match parameters.quarter_units {
        0 => Err("fixture unavailable"),
        1 => Ok(Constant(0.25)),
        _ => Ok(Constant(1.25)),
    }
}

#[test]
fn records_every_declared_trial_in_order_even_if_earlier_trials_fail() {
    let declaration: Declaration<Parameters> = serde_json::from_value(declaration()).unwrap();
    let rows = [Observation {
        decision_ms: 1,
        feature: (),
        released: Some(Released {
            at_ms: 2,
            outcome: true,
        }),
    }];
    let report = run_synthetic(declaration, &rows, build).unwrap();
    let [first, second, third] = report.results.as_slice() else {
        unreachable!("one result per declaration");
    };
    assert_eq!(
        [first.id.as_str(), second.id.as_str(), third.id.as_str()],
        ["missing", "invalid", "valid"]
    );
    assert!(
        matches!(&first.result, TrialResult::InitializationFailed { reason } if reason == "fixture unavailable")
    );
    assert!(
        matches!(&second.result, TrialResult::ScoringFailed { reason } if reason == "invalid forecast probability at row 0")
    );
    let TrialResult::Scored { report: score } = &third.result else {
        unreachable!("valid forecast should score");
    };
    assert_eq!(score.scoring.label_source, LabelSource::Synthetic);
    assert_eq!(score.scoring.row_count, 1);
    assert_eq!(score.scoring.model.brier, 0.5625);

    let mut serialized = serde_json::to_value(report).unwrap();
    assert!(
        serde_json::from_value::<glitch_stats::adaptive_trials::Report<Parameters>>(
            serialized.clone()
        )
        .is_ok()
    );
    serialized
        .pointer_mut("/results/0/result")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), true.into());
    assert!(
        serde_json::from_value::<glitch_stats::adaptive_trials::Report<Parameters>>(serialized)
            .is_err()
    );
}

#[test]
fn rejects_empty_or_ambiguous_censuses_before_initializing_any_learner() {
    for (trials, expected) in [
        (serde_json::json!([]), TrialError::Empty),
        (
            serde_json::json!([{"id": " ", "parameters": {"quarter_units": 1}}]),
            TrialError::InvalidId { row: 0 },
        ),
        (
            serde_json::json!([
                {"id": "same", "parameters": {"quarter_units": 1}},
                {"id": "same", "parameters": {"quarter_units": 2}}
            ]),
            TrialError::InvalidId { row: 1 },
        ),
    ] {
        let mut input = declaration();
        *input.get_mut("trials").unwrap() = trials;
        let parsed: Declaration<Parameters> = serde_json::from_value(input).unwrap();
        let mut initialized = false;
        let result = run_synthetic(parsed, &[], |parameters| {
            initialized = true;
            build(parameters)
        });
        assert!(!initialized);
        assert_eq!(result.unwrap_err(), expected);
    }
}

#[test]
fn rejects_unknown_declaration_and_variant_fields() {
    let mut input = declaration();
    input
        .as_object_mut()
        .unwrap()
        .insert("future".into(), true.into());
    assert!(serde_json::from_value::<Declaration<Parameters>>(input).is_err());

    let mut input = declaration();
    input
        .pointer_mut("/trials/0")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("future".into(), true.into());
    assert!(serde_json::from_value::<Declaration<Parameters>>(input).is_err());

    let mut input = declaration();
    input
        .pointer_mut("/trials/0/parameters")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("future".into(), true.into());
    assert!(serde_json::from_value::<Declaration<Parameters>>(input).is_err());
}

#[test]
fn archived_trials_preserve_proxy_provenance_cutoff_and_failures() {
    use glitch_stats::{
        adaptive_scoring::ArchivedRow,
        adaptive_trials::{ArchivedDeclaration, ArchivedReport, run_archived},
    };

    let declaration = ArchivedDeclaration {
        label_source: LabelSource::HyperliquidProxy,
        census: serde_json::from_value(declaration()).unwrap(),
    };
    let rows = [2, 3].map(|release| ArchivedRow {
        observation: Observation {
            decision_ms: release - 1,
            feature: (),
            released: Some(Released {
                at_ms: release,
                outcome: true,
            }),
        },
        settles_at_ms: release,
        label_source: LabelSource::HyperliquidProxy,
        market: None,
    });
    let report = run_archived(declaration, &rows, build).unwrap();
    assert_eq!(
        report.declaration.label_source,
        LabelSource::HyperliquidProxy
    );
    let [first, second, third] = report.results.as_slice() else {
        unreachable!("one result per declaration");
    };
    assert!(matches!(
        first.result,
        TrialResult::InitializationFailed { .. }
    ));
    assert!(matches!(second.result, TrialResult::ScoringFailed { .. }));
    let TrialResult::Scored { report: score } = &third.result else {
        unreachable!("valid forecast should score");
    };
    assert_eq!(score.scoring.label_source, LabelSource::HyperliquidProxy);
    assert_eq!(score.scoring.row_count, 1);
    assert_eq!(score.released_at_or_after_cutoff, 1);
    assert_eq!(score.scoring.model.brier, 0.5625);

    let mut serialized = serde_json::to_value(report).unwrap();
    serialized
        .pointer_mut("/declaration")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), true.into());
    assert!(serde_json::from_value::<ArchivedReport<Parameters>>(serialized).is_err());
}

#[test]
fn archived_trials_reject_mixed_sources_in_every_initialized_variant() {
    use glitch_stats::{
        adaptive_scoring::ArchivedRow,
        adaptive_trials::{ArchivedDeclaration, run_archived},
    };

    let declaration = ArchivedDeclaration {
        label_source: LabelSource::PolymarketSettlement,
        census: serde_json::from_value(declaration()).unwrap(),
    };
    let rows = [ArchivedRow {
        observation: Observation {
            decision_ms: 1,
            feature: (),
            released: None,
        },
        settles_at_ms: 2,
        label_source: LabelSource::HyperliquidProxy,
        market: None,
    }];
    let report = run_archived(declaration, &rows, build).unwrap();
    let [first, second, third] = report.results.as_slice() else {
        unreachable!("one result per declaration");
    };
    assert!(matches!(
        first.result,
        TrialResult::InitializationFailed { .. }
    ));
    for record in [second, third] {
        assert!(
            matches!(&record.result, TrialResult::ScoringFailed { reason } if reason.contains("label source"))
        );
    }
}
