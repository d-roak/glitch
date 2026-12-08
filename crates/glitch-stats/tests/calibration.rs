#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::unwrap_used
)]

use glitch_stats::{
    calibration::{self, Config, Error},
    scoring::{self, Dataset, LabelSource, Row},
};

fn block(start: i64, low: f64, high: f64) -> Dataset {
    let rows = (0..100)
        .map(|index| Row {
            label_source: LabelSource::Synthetic,
            forecast_at_ms: start + index,
            settles_at_ms: start + index + 10,
            outcome: if index < 50 { index < 10 } else { index < 90 },
            model: if index < 50 { low } else { high },
            market_mid: None,
            market_ask: None,
            normal_scenario: None,
        })
        .collect();
    Dataset {
        label_source: LabelSource::Synthetic,
        rows,
    }
}

fn config() -> Config {
    Config {
        cutoff_ms: 200,
        scoring: scoring::Config {
            label_source: LabelSource::Synthetic,
            base_rate: 0.5,
            base_rate_known_at_ms: 0,
            bins: 10,
        },
    }
}

#[test]
fn fits_identity_and_improves_overconfidence_on_a_later_block() {
    let identity =
        calibration::evaluate(&config(), &block(0, 0.2, 0.8), &block(200, 0.2, 0.8)).unwrap();
    assert_eq!(identity.slope.to_bits(), 1.0_f64.to_bits());
    assert_eq!(
        identity.before.model.brier.to_bits(),
        identity.after.model.brier.to_bits()
    );

    let report =
        calibration::evaluate(&config(), &block(0, 0.05, 0.95), &block(200, 0.05, 0.95)).unwrap();
    assert!((report.slope - 4.0_f64.ln() / 19.0_f64.ln()).abs() < 1e-12);
    assert!((report.before.model.brier - 0.1825).abs() < 1e-12);
    assert!((report.after.model.brier - 0.16).abs() < 1e-12);
    assert!(report.after.model.log_loss < report.before.model.log_loss);
    assert_eq!(report.intercept.to_bits(), 0.0_f64.to_bits());
}

#[test]
fn later_labels_and_forecasts_cannot_change_the_map() {
    let fit = block(0, 0.05, 0.95);
    let test = block(200, 0.05, 0.95);
    let mut adversarial = test.clone();
    for row in &mut adversarial.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let before = calibration::evaluate(&config(), &fit, &test).unwrap();
    let after = calibration::evaluate(&config(), &fit, &adversarial).unwrap();
    assert_eq!(before.slope.to_bits(), after.slope.to_bits());
    assert!(after.after.model.brier > before.after.model.brier);
}

#[test]
fn rejects_cutoff_overlap_and_undefined_logits() {
    let test = block(200, 0.05, 0.95);
    assert!(matches!(
        calibration::evaluate(&config(), &block(91, 0.05, 0.95), &test),
        Err(Error::Chronology)
    ));
    assert!(matches!(
        calibration::evaluate(&config(), &block(0, 0.05, 0.95), &block(199, 0.05, 0.95)),
        Err(Error::Chronology)
    ));
    assert!(matches!(
        calibration::evaluate(&config(), &block(0, 0.0, 0.95), &test),
        Err(Error::Probability)
    ));
    assert!(matches!(
        calibration::evaluate(&config(), &block(0, 0.5, 0.5), &test),
        Err(Error::Unidentified)
    ));
}

#[test]
fn extreme_open_probabilities_remain_open_and_ordered() {
    let fit = block(0, 0.45, 0.55);
    let test = block(200, f64::from_bits(1), 1.0 - f64::EPSILON / 2.0);
    let report = calibration::evaluate(&config(), &fit, &test).unwrap();
    let probabilities: Vec<_> = report
        .after
        .isotonic
        .iter()
        .map(|block| block.low_probability)
        .collect();
    assert!(
        matches!(probabilities.as_slice(), [low, high] if 0.0 < *low && low < high && *high < 1.0)
    );
}

#[test]
fn schemas_reject_unknown_fields() {
    let mut declaration = serde_json::to_value(config()).unwrap();
    declaration
        .as_object_mut()
        .unwrap()
        .insert("refit".into(), true.into());
    assert!(serde_json::from_value::<Config>(declaration).is_err());

    let report =
        calibration::evaluate(&config(), &block(0, 0.2, 0.8), &block(200, 0.2, 0.8)).unwrap();
    let mut report = serde_json::to_value(report).unwrap();
    report
        .as_object_mut()
        .unwrap()
        .insert("live".into(), true.into());
    assert!(serde_json::from_value::<calibration::Report>(report).is_err());
}
