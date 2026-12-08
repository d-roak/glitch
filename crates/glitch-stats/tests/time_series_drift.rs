#![allow(clippy::disallowed_types, clippy::float_arithmetic)]

use glitch_stats::relative_drift::ReturnWindow;
use glitch_stats::time_series_drift::{Scale, TRIALS, Trial, feature};

const END: u64 = 18_000_000;
const DECISION: u64 = END + 100;

fn inputs(trial: Trial) -> (ReturnWindow, Scale) {
    (
        ReturnWindow {
            start_ms: END - trial.lookback_ms(),
            end_ms: END,
            available_ms: END + 50,
            log_return: 0.125,
        },
        Scale {
            lookback_ms: trial.lookback_ms(),
            through_ms: END,
            available_ms: DECISION,
            sigma: 0.25,
        },
    )
}

#[test]
fn freezes_both_signs_at_both_horizons_and_scales_log_odds()
-> Result<(), Box<dyn std::error::Error>> {
    let names = [
        "time_series_1h_positive",
        "time_series_1h_negative",
        "time_series_4h_positive",
        "time_series_4h_negative",
    ];
    let horizons = [3_600_000, 3_600_000, 14_400_000, 14_400_000];
    for (((trial, name), horizon), expected) in TRIALS
        .into_iter()
        .zip(names)
        .zip(horizons)
        .zip([0.5_f64, -0.5, 0.5, -0.5])
    {
        assert_eq!(serde_json::to_value(trial)?, name);
        assert_eq!(trial.lookback_ms(), horizon);
        let (window, scale) = inputs(trial);
        assert_eq!(
            feature(DECISION, trial, window, scale)?.to_bits(),
            expected.to_bits()
        );
    }
    Ok(())
}

#[test]
fn rejects_stale_misaligned_and_unavailable_inputs() {
    let trial = Trial::Hours1Positive;
    let (window, scale) = inputs(trial);
    for invalid in [
        ReturnWindow {
            start_ms: window.start_ms + 1,
            ..window
        },
        ReturnWindow {
            available_ms: DECISION + 1,
            ..window
        },
        ReturnWindow {
            available_ms: END - 1,
            ..window
        },
    ] {
        assert!(feature(DECISION, trial, invalid, scale).is_err());
    }
    assert!(feature(END + 300_000, trial, window, scale).is_err());
    assert!(feature(0, trial, window, scale).is_err());
    for invalid in [
        Scale {
            lookback_ms: 14_400_000,
            ..scale
        },
        Scale {
            through_ms: END + 1,
            ..scale
        },
        Scale {
            available_ms: DECISION + 1,
            ..scale
        },
        Scale {
            available_ms: END - 1,
            ..scale
        },
    ] {
        assert!(feature(DECISION, trial, window, invalid).is_err());
    }
}

#[test]
fn rejects_invalid_statistics_and_unknown_schema_fields() {
    let trial = Trial::Hours1Negative;
    let (window, scale) = inputs(trial);
    for sigma in [0.0, -0.25, f64::NAN, f64::INFINITY, f64::MIN_POSITIVE] {
        let extreme = ReturnWindow {
            log_return: f64::MAX,
            ..window
        };
        assert!(feature(DECISION, trial, extreme, Scale { sigma, ..scale }).is_err());
    }
    assert!(
        feature(
            DECISION,
            trial,
            ReturnWindow {
                log_return: f64::NAN,
                ..window
            },
            scale
        )
        .is_err()
    );
    let unknown = r#"{"lookback_ms":3600000,"through_ms":18000000,"available_ms":18000100,"sigma":0.25,"extra":true}"#;
    assert!(serde_json::from_str::<Scale>(unknown).is_err());
    assert!(serde_json::from_str::<Trial>(r#""time_series_2h_positive""#).is_err());
}
