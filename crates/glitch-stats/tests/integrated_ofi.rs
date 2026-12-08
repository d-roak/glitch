#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use glitch_data::tick::order_flow::OrderFlow;
use glitch_stats::integrated_ofi::{Error, IntegratedOfi, Observation};

fn flow(values: [i64; 5], depth: i64) -> OrderFlow<5> {
    OrderFlow {
        approximate: true,
        normalized_numerators: values.map(Into::into),
        depth_denominator: depth.into(),
    }
}

fn observation(decision_ms: u64, flow: &OrderFlow<5>) -> Observation<'_> {
    Observation { decision_ms, flow }
}

#[test]
fn fits_centered_covariance_and_projects_uncentered_ofi_with_unit_l1_weights() {
    // All variation is along (0, 2, -1, 0, 0). The common offset on
    // level one is deliberately larger than any of the varying levels.
    let low = flow([100, -2, 1, 0, 0], 1);
    let high = flow([200, 4, -2, 0, 0], 2);
    let training = [observation(10, &low), observation(20, &high)];
    let model = IntegratedOfi::fit(&training, 30).unwrap();
    let weights = model.weights();
    for (actual, expected) in weights
        .into_iter()
        .zip([0.0, 2.0 / 3.0, -1.0 / 3.0, 0.0, 0.0])
    {
        assert!((actual - expected).abs() < 1e-12);
    }
    assert!((weights.into_iter().map(f64::abs).sum::<f64>() - 1.0).abs() < 1e-12);
    let test = flow([0, 2, 1, 0, 0], 3);
    let projected = model.project(observation(30, &test)).unwrap();
    assert!(projected.approximate);
    assert!((projected.value - 1.0 / 3.0).abs() < 1e-12);
}

#[test]
fn rejects_future_training_rows_and_out_of_order_or_repeated_decisions() {
    let a = flow([-1, 0, 0, 0, 0], 1);
    let b = flow([1, 0, 0, 0, 0], 1);
    let training = [observation(10, &a), observation(20, &b)];
    let model = IntegratedOfi::fit(&training, 30).unwrap();
    assert_eq!(
        IntegratedOfi::fit(&training, 20).unwrap_err(),
        Error::Chronology
    );
    assert_eq!(
        IntegratedOfi::fit(&[training[1], training[0]], 30).unwrap_err(),
        Error::Chronology
    );
    assert_eq!(
        IntegratedOfi::fit(&[training[0], training[0]], 30).unwrap_err(),
        Error::Chronology
    );
    assert_eq!(
        model.project(observation(29, &b)).unwrap_err(),
        Error::Chronology
    );
    let extreme = flow([0, 0, 0, 0, 1_000_000], 1);
    let prediction = model.project(observation(30, &b)).unwrap();
    model.project(observation(31, &extreme)).unwrap();
    assert_eq!(model.project(observation(30, &b)).unwrap(), prediction);
}

#[test]
fn rejects_insufficient_constant_and_tied_training_samples() {
    let left = flow([-1, 0, 0, 0, 0], 1);
    let right = flow([1, 0, 0, 0, 0], 1);
    let down = flow([0, -1, 0, 0, 0], 1);
    let up = flow([0, 1, 0, 0, 0], 1);
    assert_eq!(
        IntegratedOfi::fit(&[], 50).unwrap_err(),
        Error::InsufficientTraining
    );
    assert_eq!(
        IntegratedOfi::fit(&[observation(10, &left), observation(20, &left)], 50).unwrap_err(),
        Error::DegenerateCovariance
    );
    let tied = [left, right, down, up];
    let training = std::array::from_fn::<_, 4, _>(|index| observation(index as u64, &tied[index]));
    assert_eq!(
        IntegratedOfi::fit(&training, 50).unwrap_err(),
        Error::DegenerateCovariance
    );
}

#[test]
fn rejects_invalid_depth_and_lossy_decimal_terms_at_fit_and_projection() {
    let a = flow([-1, 0, 0, 0, 0], 1);
    let b = flow([1, 0, 0, 0, 0], 1);
    let model = IntegratedOfi::fit(&[observation(10, &a), observation(20, &b)], 30).unwrap();
    for (invalid, error) in [
        (flow([0; 5], 0), Error::InvalidDepth),
        (flow([0; 5], -1), Error::InvalidDepth),
        (
            flow([9_007_199_254_740_993, 0, 0, 0, 0], 1),
            Error::NumericRange,
        ),
    ] {
        assert_eq!(
            IntegratedOfi::fit(&[observation(10, &a), observation(20, &invalid)], 30).unwrap_err(),
            error
        );
        assert_eq!(model.project(observation(30, &invalid)).unwrap_err(), error);
    }
}

#[test]
fn selects_the_leading_axis_in_the_presence_of_other_variation() {
    // Orthogonal pairs with variances proportional to 27, 2, 1 and 4.
    let samples = [
        flow([3, 0, 3, 0, -3], 1),
        flow([-3, 0, -3, 0, 3], 1),
        flow([1, 0, -1, 0, 0], 1),
        flow([-1, 0, 1, 0, 0], 1),
        flow([0, 1, 0, 0, 0], 1),
        flow([0, -1, 0, 0, 0], 1),
        flow([0, 0, 0, 2, 0], 1),
        flow([0, 0, 0, -2, 0], 1),
    ];
    let training =
        std::array::from_fn::<_, 8, _>(|index| observation(index as u64, &samples[index]));
    let model = IntegratedOfi::fit(&training, 8).unwrap();
    // The global sign is arbitrary for equal-magnitude leading loadings.
    let [first, second, third, fourth, fifth] = model.weights();
    assert!((first.abs() - 1.0 / 3.0).abs() < 1e-12);
    assert!((first - third).abs() < 1e-12);
    assert!((first + fifth).abs() < 1e-12);
    assert!(second.abs() < 1e-12 && fourth.abs() < 1e-12);
}
