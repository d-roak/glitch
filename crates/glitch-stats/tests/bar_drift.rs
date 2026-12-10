#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::unwrap_used
)]

use glitch_stats::bar_drift::{BarFeatures, DriftError, Model, Sample, TRIALS, Trial, features};
use glitch_stats::relative_drift::ReturnWindow;

const BAR: u64 = 300_000;

fn input(end_ms: u64, bars: u64, log_return: f64, relative_volume: f64) -> BarFeatures {
    BarFeatures {
        window: ReturnWindow {
            start_ms: end_ms - bars * BAR,
            end_ms,
            available_ms: end_ms,
            log_return,
        },
        volume_available_ms: end_ms,
        relative_volume,
    }
}

fn training() -> [Sample; 2] {
    [
        Sample {
            decision_ms: BAR,
            features: input(BAR, 1, 0.01, 3.0),
            baseline_logit: 0.0,
            outcome: true,
            label_available_ms: 2 * BAR,
        },
        Sample {
            decision_ms: 2 * BAR,
            features: input(2 * BAR, 1, -0.01, 3.0),
            baseline_logit: 0.0,
            outcome: false,
            label_available_ms: 3 * BAR,
        },
    ]
}

#[test]
fn grid_and_interaction_arithmetic_are_frozen() {
    assert_eq!(TRIALS.map(Trial::bars), [1, 1, 3, 3, 6, 6, 12, 12]);
    let names = TRIALS.map(|trial| serde_json::to_value(trial).unwrap());
    assert_eq!(
        names,
        [
            "bar1_positive",
            "bar1_negative",
            "bar3_positive",
            "bar3_negative",
            "bar6_positive",
            "bar6_negative",
            "bar12_positive",
            "bar12_negative"
        ]
    );
    assert!(serde_json::from_str::<Trial>("\"bar2_positive\"").is_err());
    let end = 12 * BAR;
    for &[positive_trial, negative_trial] in TRIALS.as_chunks::<2>().0 {
        let predictors = input(end, positive_trial.bars(), -0.01, 3.0);
        let positive = features(end, positive_trial, predictors).unwrap();
        let negative = features(end, negative_trial, predictors).unwrap();
        let scaled_return = (-1.0_f64).tanh();
        assert_eq!(positive, [scaled_return, -1.0, scaled_return * 0.5]);
        assert_eq!(negative, positive.map(|value| -value));
        let neutral = input(end, positive_trial.bars(), 0.0, 0.0);
        assert_eq!(features(end, positive_trial, neutral).unwrap(), [0.0; 3]);
    }
}

#[test]
fn malformed_or_unobservable_inputs_are_rejected() {
    let end = 12 * BAR;
    let trial = TRIALS[0];
    let valid = input(end, 1, 0.01, 1.0);
    for invalid in [
        input(end - BAR, 1, 0.01, 1.0),
        input(end, 3, 0.01, 1.0),
        input(end, 1, f64::NAN, 1.0),
        input(end, 1, 0.01, -1.0),
        input(end, 1, 0.01, f64::INFINITY),
        BarFeatures {
            volume_available_ms: end + 1,
            ..valid
        },
        BarFeatures {
            volume_available_ms: end - 1,
            ..valid
        },
    ] {
        assert_eq!(
            features(end, trial, invalid),
            Err(DriftError::InvalidFeatures)
        );
    }
    let mut payload = serde_json::to_value(valid).unwrap();
    payload
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), serde_json::json!(true));
    assert!(serde_json::from_value::<BarFeatures>(payload).is_err());
}

#[test]
fn fit_preserves_baseline_when_signed_signal_has_no_support() {
    let rows = training();
    let cutoff = 3 * BAR;
    let forecast = input(cutoff, 1, 0.01, 3.0);
    let aligned = Model::fit(TRIALS[0], cutoff, &rows).unwrap();
    let opposed = Model::fit(TRIALS[1], cutoff, &rows).unwrap();
    let baseline_logit = -0.5;
    let predicted = aligned.logit(cutoff, forecast, baseline_logit).unwrap();
    assert!(predicted > baseline_logit);
    assert_eq!(
        opposed.logit(cutoff, forecast, baseline_logit).unwrap(),
        baseline_logit
    );

    // All predictors are proportional on this symmetric fixture. The ridge
    // optimum has weights proportional to x. Check its scalar score equation.
    let x = features(cutoff, TRIALS[0], forecast).unwrap();
    let norm_squared: f64 = x.iter().map(|value| value * value).sum();
    let offset = predicted - baseline_logit;
    assert!((offset - norm_squared / (1.0 + offset.exp())).abs() < 1e-12);
}

#[test]
fn fit_requires_a_chronological_available_two_class_sample() {
    let [first, second] = training();
    let cutoff = 3 * BAR;
    for rows in [
        [first, first],
        [second, first],
        [
            first,
            Sample {
                outcome: true,
                ..second
            },
        ],
        [
            first,
            Sample {
                label_available_ms: cutoff + 1,
                ..second
            },
        ],
        [
            first,
            Sample {
                label_available_ms: second.decision_ms,
                ..second
            },
        ],
        [
            first,
            Sample {
                baseline_logit: f64::NAN,
                ..second
            },
        ],
    ] {
        assert_eq!(
            Model::fit(TRIALS[0], cutoff, &rows).unwrap_err(),
            DriftError::InvalidTraining
        );
    }
    assert_eq!(
        Model::fit(TRIALS[0], cutoff, &[]).unwrap_err(),
        DriftError::InvalidTraining
    );
    let model = Model::fit(TRIALS[0], cutoff, &[first, second]).unwrap();
    assert_eq!(
        model.logit(cutoff - 1, second.features, 0.0),
        Err(DriftError::InvalidForecast)
    );
}
