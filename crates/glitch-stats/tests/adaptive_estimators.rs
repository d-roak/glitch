#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::unwrap_used,
    clippy::indexing_slicing
)]

use glitch_stats::adaptive_estimators::{
    BetaConfig, DiscountedBeta, Error, LocalLevel, LocalLevelConfig, OnlineLogistic,
    OnlineLogisticConfig, TvpConfig, TvpRegression,
};
use glitch_stats::adaptive_replay::{Learner, Observation, Released, replay};

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-10, "{actual} != {expected}");
}

fn local() -> LocalLevel {
    LocalLevel::new(LocalLevelConfig {
        mean: 10.0,
        variance: 1.0,
        process_variance: 1.0,
        measurement_variance: 2.0,
    })
    .unwrap()
}

fn beta(discount: f64) -> DiscountedBeta {
    DiscountedBeta::new(BetaConfig {
        alpha: 1.0,
        beta: 1.0,
        discount,
    })
    .unwrap()
}

fn logistic(step: f64) -> OnlineLogistic {
    OnlineLogistic::new(OnlineLogisticConfig {
        weights: vec![0.0],
        step,
        l2: 0.1,
    })
    .unwrap()
}

fn regression(coefficients: Vec<f64>, process_variance: f64) -> TvpRegression {
    TvpRegression::new(TvpConfig {
        coefficients,
        variance: 1.0,
        process_variance,
        measurement_variance: 2.0,
    })
    .unwrap()
}

#[test]
fn scalar_kalman_matches_one_column_tvp() {
    let mut scalar = local();
    scalar.update(&(), &14.0).unwrap();
    close(scalar.mean(), 12.0);
    close(scalar.variance(), 1.0);

    let mut tvp = regression(vec![10.0], 1.0);
    tvp.update(&vec![1.0], &14.0).unwrap();
    assert_eq!(
        scalar.predict(&()).unwrap(),
        tvp.predict(&vec![1.0]).unwrap()
    );
}

#[test]
fn beta_keeps_the_prior_fixed_and_inverts_the_cdf() {
    let mut learner = beta(0.5);
    learner.update(&(), &true).unwrap();
    close(learner.lower_bound(0.05).unwrap(), 0.05_f64.sqrt());
    close(learner.lower_bound(0.95).unwrap(), 0.95_f64.sqrt());
    learner.update(&(), &false).unwrap();
    assert_eq!(learner.shapes(), (1.5, 2.0));
    close(learner.lower_bound(0.265625).unwrap(), 0.25);
}

#[test]
fn undiscounted_beta_matches_batch_counts() {
    let mut learner = beta(1.0);
    for label in [true, false, false, true, true] {
        learner.update(&(), &label).unwrap();
    }
    assert_eq!(learner.shapes(), (4.0, 3.0));
}

#[test]
fn static_tvp_matches_the_batch_gaussian_posterior() {
    let mut learner = regression(vec![0.0, 0.0], 0.0);
    learner.update(&vec![1.0, 0.0], &2.0).unwrap();
    learner.update(&vec![1.0, 1.0], &4.0).unwrap();
    let first = learner.predict(&vec![1.0, 0.0]).unwrap();
    let second = learner.predict(&vec![0.0, 1.0]).unwrap();
    let combined = learner.predict(&vec![1.0, 1.0]).unwrap();
    close(first.mean, 14.0 / 11.0);
    close(second.mean, 10.0 / 11.0);
    close(combined.variance, 2.0 + 10.0 / 11.0);
}

#[test]
fn fixed_step_logistic_approaches_the_penalized_batch_solution() {
    use rand_chacha::ChaCha8Rng;
    use rand_chacha::rand_core::{RngCore, SeedableRng};

    let mut rng = ChaCha8Rng::seed_from_u64(809);
    let mut learner = logistic(0.00005);
    let mut positives = 0;
    let feature = vec![1.0];
    for _ in 0..400_000 {
        let label = rng.next_u32() % 4 != 0;
        positives += u32::from(label);
        learner.update(&feature, &label).unwrap();
    }
    let p = learner.predict(&feature).unwrap();
    let batch_rate = f64::from(positives) / 400_000.0;
    assert!((p - batch_rate + 0.1 * (p / (1.0 - p)).ln()).abs() < 0.005);
}

fn check_causality<F: Clone, L: Copy, M: Learner<F, L> + Clone>(
    learner: M,
    feature: F,
    changed_feature: F,
    outcome: L,
    changed_outcome: L,
) where
    M::Error: std::fmt::Debug,
    M::Prediction: std::fmt::Debug + PartialEq,
{
    let rows = [0, 2, 4, 6].map(|decision_ms| Observation {
        decision_ms,
        feature: feature.clone(),
        released: Some(Released {
            at_ms: decision_ms + 2,
            outcome,
        }),
    });
    let baseline = replay(learner.clone(), &rows).unwrap();
    for end in 1..=rows.len() {
        let cutoff = rows[end - 1].decision_ms;
        let mut changed = rows.clone();
        for row in &mut changed[end..] {
            row.feature = changed_feature.clone();
        }
        for release in changed.iter_mut().filter_map(|row| row.released.as_mut()) {
            if release.at_ms >= cutoff {
                release.at_ms += 20;
                release.outcome = changed_outcome;
            }
        }
        assert_eq!(
            baseline[..end],
            replay(learner.clone(), &changed).unwrap()[..end]
        );
        assert_eq!(
            baseline[..end],
            replay(learner.clone(), &rows[..end]).unwrap()
        );
    }
    assert_eq!(baseline[0], baseline[1]);
    assert_ne!(baseline[1], baseline[2]);
    let mut delayed = rows;
    delayed[0].released.as_mut().unwrap().at_ms = 4;
    assert_eq!(replay(learner, &delayed).unwrap()[2], baseline[1]);
}

#[test]
fn all_estimators_obey_release_timing_and_prefix_invariance() {
    check_causality(local(), (), (), 14.0, 20.0);
    check_causality(beta(0.5), (), (), true, false);
    check_causality(logistic(0.1), vec![1.0], vec![-3.0], true, false);
    check_causality(regression(vec![0.0], 0.0), vec![1.0], vec![-3.0], 2.0, 5.0);
}

#[test]
fn rejected_updates_are_atomic() {
    let mut scalar = local();
    let old = scalar.clone();
    assert_eq!(scalar.update(&(), &f64::NAN), Err(Error::NonfiniteInput));
    assert_eq!(scalar, old);

    let mut logit = logistic(0.1);
    let old = logit.clone();
    assert_eq!(logit.update(&vec![], &true), Err(Error::FeatureDimension));
    assert_eq!(logit, old);

    let mut tvp = regression(vec![0.0, 0.0], 1.0);
    let old = tvp.clone();
    assert_eq!(
        tvp.update(&vec![1.0, f64::MAX], &2.0),
        Err(Error::Numerical)
    );
    assert_eq!(tvp, old);
}

#[test]
fn invalid_declarations_and_probability_bounds_are_rejected() {
    assert_eq!(
        LocalLevel::new(LocalLevelConfig {
            mean: 10.0,
            variance: 1.0,
            process_variance: 0.0,
            measurement_variance: 0.0,
        }),
        Err(Error::InvalidConfig)
    );
    assert_eq!(beta(1.0).lower_bound(1.0), Err(Error::InvalidTail));
    assert!(
        serde_json::from_str::<BetaConfig>(r#"{"alpha":1,"beta":1,"discount":0.5,"ignored":true}"#)
            .is_err()
    );
}

#[test]
fn logistic_uses_release_order_and_gradients_at_current_weights() {
    let feature = vec![1.0];
    let rows = [
        Observation {
            decision_ms: 0,
            feature: feature.clone(),
            released: Some(Released {
                at_ms: 3,
                outcome: true,
            }),
        },
        Observation {
            decision_ms: 1,
            feature: feature.clone(),
            released: Some(Released {
                at_ms: 2,
                outcome: false,
            }),
        },
        Observation {
            decision_ms: 4,
            feature,
            released: None,
        },
    ];
    let forecasts = replay(logistic(0.5), &rows).unwrap();
    let sigmoid = |value: f64| 1.0 / (1.0 + (-value).exp());
    let first_weight = -0.25;
    let second_weight = 0.95 * first_weight + 0.5 * (1.0 - sigmoid(first_weight));
    close(forecasts[2], sigmoid(second_weight));
}

#[test]
fn joseph_update_retains_measurement_variance_at_unit_gain() {
    let mut learner = TvpRegression::new(TvpConfig {
        coefficients: vec![0.0],
        variance: 1e20,
        process_variance: 0.0,
        measurement_variance: 2.0,
    })
    .unwrap();
    let feature = vec![1.0];
    learner.update(&feature, &1.0).unwrap();
    close(learner.predict(&feature).unwrap().variance, 4.0);
}
