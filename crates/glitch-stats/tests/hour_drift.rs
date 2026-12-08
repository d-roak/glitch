#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use glitch_stats::hour_drift::{HourFit, HourReturn, TRIALS};

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

fn row(day: u64, hour: u64, log_return: f64) -> HourReturn {
    let start_ms = day * DAY + hour * HOUR;
    HourReturn {
        start_ms,
        available_ms: start_ms + HOUR,
        log_return,
    }
}

#[test]
fn pooled_noise_shrinks_means_and_both_declared_signs_use_the_same_fit() {
    // At hours 0 and 1 the means are both 0.1, with counts 1 and 2.
    // Hour 2 has mean -0.2. Pooled within-hour variance is 0.005.
    let rows = [
        row(0, 0, 0.1),
        row(0, 1, 0.05),
        row(0, 2, -0.25),
        row(1, 1, 0.15),
        row(1, 2, -0.15),
    ];
    let fit = HourFit::fit(&rows, 2 * DAY).unwrap();
    // Prior variance = (0.01 + 0.01 + 0.04)/3 - 0.005*(1 + 1/2 + 1/2)/3.
    let prior = 1.0 / 60.0;
    let sparse = fit.feature(2 * DAY, TRIALS[0]).unwrap();
    let dense = fit.feature(2 * DAY + HOUR, TRIALS[0]).unwrap();
    assert!((sparse - 0.1 * prior / (prior + 0.005)).abs() < 1e-12);
    assert!((dense - 0.1 * prior / (prior + 0.0025)).abs() < 1e-12);
    assert!(0.0 < sparse && sparse < dense && dense < 0.1);
    assert!((fit.feature(2 * DAY, TRIALS[1]).unwrap() + sparse).abs() < 1e-12);
    assert!(fit.feature(2 * DAY + 3 * HOUR, TRIALS[0]).is_err());
    assert!(fit.feature(2 * DAY - 1, TRIALS[0]).is_err());
}

#[test]
fn rejects_future_duplicate_misaligned_and_nonfinite_observations() {
    let rows = [row(0, 0, 0.1), row(0, 1, 0.2), row(1, 0, 0.3)];
    let cutoff = DAY + HOUR;
    assert!(HourFit::fit(&rows, cutoff).is_ok());
    assert!(HourFit::fit(&rows, cutoff - 1).is_err());
    for bad in [
        rows[1],
        HourReturn {
            start_ms: DAY + 1,
            ..rows[2]
        },
        HourReturn {
            available_ms: cutoff - 1,
            ..rows[2]
        },
        HourReturn {
            log_return: f64::NAN,
            ..rows[2]
        },
    ] {
        assert!(HourFit::fit(&[rows[0], rows[1], bad], cutoff).is_err());
    }
    assert!(HourFit::fit(&rows[..2], cutoff).is_err());
}

#[test]
fn noise_without_an_hour_effect_collapses_to_zero() {
    let rows = [
        row(0, 0, 0.1),
        row(0, 1, 0.1),
        row(1, 0, -0.1),
        row(1, 1, -0.1),
    ];
    let fit = HourFit::fit(&rows, 2 * DAY).unwrap();
    assert!(fit.feature(2 * DAY, TRIALS[0]).unwrap().abs() < f64::EPSILON);
}

#[test]
fn rejects_unknown_schema_fields_and_freezes_trial_names() {
    assert!(
        serde_json::from_str::<HourReturn>(
            r#"{"start_ms":0,"available_ms":3600000,"log_return":0,"extra":false}"#
        )
        .is_err()
    );
    assert_eq!(
        serde_json::to_string(&TRIALS).unwrap(),
        r#"["utc_hour_positive","utc_hour_negative"]"#
    );
}

#[test]
fn fit_rejects_returns_with_delayed_availability_past_the_cutoff() {
    let last = row(1, 0, 0.3);
    let cutoff = last.available_ms;
    let rows = [
        row(0, 0, 0.1),
        row(0, 1, 0.2),
        HourReturn {
            available_ms: cutoff + 1,
            ..last
        },
    ];
    assert!(HourFit::fit(&rows, cutoff).is_err());
    assert!(HourFit::fit(&rows, cutoff + 1).is_ok());
}
