#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::panic
)]

use glitch_stats::lead_lag::{EstimateError, LagGrid, Sample, TrialOutcome, estimate};

fn samples(times: &[i64], levels: &[f64]) -> Vec<Sample> {
    times
        .iter()
        .zip(levels)
        .map(|(&time_ms, &level)| Sample { time_ms, level })
        .collect()
}

#[test]
fn asynchronous_pair_recovers_known_positive_and_negative_lags() {
    // The second stream observes the same changes 20 ms later, with irregular
    // sampling around each change and an extra unchanged observation.
    let x = samples(&[0, 10, 21, 30, 43, 50], &[0., 1., -1., 2., -2., 3.]);
    let y = samples(
        &[20, 29, 41, 52, 62, 70, 72],
        &[0., 1., -1., 2., -2., 3., 3.],
    );
    let grid = LagGrid {
        lags_ms: vec![-20, 0, 20, 500],
    };
    let report = estimate(&grid, &x, &y).unwrap();
    assert_eq!(report.best_lags_ms, [20]);
    assert_eq!(report.trials.len(), 4);
    assert_eq!(report.trials[3].outcome, TrialOutcome::NoOverlap {});
    assert_eq!(estimate(&grid, &y, &x).unwrap().best_lags_ms, [-20]);
}

#[test]
fn one_increment_can_overlap_multiple_increments_but_touching_is_excluded() {
    let x = samples(&[0, 10, 20], &[0., 2., 7.]);
    let y = samples(&[0, 5, 10], &[0., 3., 7.]);
    let grid = LagGrid { lags_ms: vec![0] };
    let report = estimate(&grid, &x, &y).unwrap();
    let TrialOutcome::Measured {
        covariance,
        overlap_pairs,
        ..
    } = report.trials[0].outcome
    else {
        panic!("expected a measured trial");
    };
    assert_eq!(overlap_pairs, 2);
    assert!((covariance - 14.).abs() < f64::EPSILON);
}

#[test]
fn rejects_bad_grid_and_unsorted_or_nonfinite_input() {
    let good = samples(&[0, 10], &[0., 1.]);
    for lags_ms in [vec![], vec![0, 0], vec![1, 0]] {
        assert_eq!(
            estimate(&LagGrid { lags_ms }, &good, &good).unwrap_err(),
            EstimateError::Grid
        );
    }
    let grid = LagGrid { lags_ms: vec![0] };
    for bad in [
        samples(&[0, 0], &[0., 1.]),
        samples(&[1, 0], &[0., 1.]),
        samples(&[0, 1], &[0., f64::NAN]),
        samples(&[0], &[0.]),
        samples(&[0, 1], &[-f64::MAX, f64::MAX]),
    ] {
        assert_eq!(
            estimate(&grid, &good, &bad).unwrap_err(),
            EstimateError::Samples
        );
    }
}

#[test]
fn flat_series_retains_all_trials_without_selecting_a_peak() {
    let flat = samples(&[0, 10], &[1., 1.]);
    let moving = samples(&[0, 10], &[0., 2.]);
    let grid = LagGrid {
        lags_ms: vec![0, 100],
    };
    let report = estimate(&grid, &flat, &moving).unwrap();
    assert!(report.best_lags_ms.is_empty());
    assert_eq!(report.trials[0].outcome, TrialOutcome::ZeroVariation {});
    assert_eq!(report.trials[1].outcome, TrialOutcome::NoOverlap {});
}

#[test]
fn tied_peaks_and_unrepresentable_statistics_are_visible() {
    let grid = LagGrid {
        lags_ms: vec![-1, 0, 1],
    };
    let ordinary = samples(&[0, 10], &[0., 1.]);
    let report = estimate(&grid, &ordinary, &ordinary).unwrap();
    assert_eq!(report.best_lags_ms, [-1, 0, 1]);
    let huge = samples(&[0, 10], &[0., f64::MAX]);
    let report = estimate(&grid, &huge, &huge).unwrap();
    assert!(report.best_lags_ms.is_empty());
    assert!(
        report
            .trials
            .iter()
            .all(|trial| trial.outcome == TrialOutcome::UnrepresentableStatistic {})
    );
}

#[test]
fn schemas_reject_extra_fields() {
    use glitch_stats::lead_lag::{Report, Trial};
    assert!(serde_json::from_str::<LagGrid>(r#"{"lags_ms":[0],"extra":0}"#).is_err());
    assert!(serde_json::from_str::<Sample>(r#"{"time_ms":0,"level":0,"extra":0}"#).is_err());
    assert!(
        serde_json::from_str::<Report>(
            r#"{"grid":{"lags_ms":[0]},"trials":[],"best_lags_ms":[],"extra":0}"#,
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<Trial>(
            r#"{"lag_ms":0,"outcome":{"status":"no_overlap","extra":0}}"#,
        )
        .is_err()
    );
}
