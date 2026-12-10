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
        paired_hac_lags: None,
        reliability_hac_lags: None,
        platt_coefficient_hac_lags: None,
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

fn isotonic_config() -> calibration::IsotonicConfig {
    calibration::IsotonicConfig {
        split: config(),
        min_rows_per_step: 200,
    }
}

fn replicated(mut data: Dataset) -> Dataset {
    data.rows = data
        .rows
        .into_iter()
        .flat_map(|row| std::iter::repeat_n(row, 4))
        .collect();
    data
}

#[test]
fn isotonic_rejects_small_steps_even_when_the_fit_block_is_large() {
    let fit = replicated(block(0, 0.05, 0.95));
    let test = block(200, 0.05, 0.95);
    let mut declaration = isotonic_config();
    declaration.min_rows_per_step = 201;
    assert!(matches!(
        calibration::evaluate_isotonic(&declaration, &fit, &test),
        Err(Error::IsotonicStepTooSmall {
            rows: 200,
            minimum: 201
        })
    ));
    declaration.min_rows_per_step = 199;
    assert!(matches!(
        calibration::evaluate_isotonic(&declaration, &fit, &test),
        Err(Error::IsotonicMinimum)
    ));
}

#[test]
fn isotonic_scores_later_rows_and_freezes_the_fit() {
    let fit = replicated(block(0, 0.05, 0.95));
    let test = block(200, 0.05, 0.95);
    let report = calibration::evaluate_isotonic(&isotonic_config(), &fit, &test).unwrap();
    assert!((report.before.model.brier - 0.1825).abs() < 1e-12);
    assert!((report.after.model.brier - 0.16).abs() < 1e-12);
    assert!(report.after.model.log_loss < report.before.model.log_loss);
    assert_eq!(report.steps.len(), 2);

    let mut adversarial = test;
    for row in &mut adversarial.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let changed = calibration::evaluate_isotonic(&isotonic_config(), &fit, &adversarial).unwrap();
    assert_eq!(
        serde_json::to_value(report.steps).unwrap(),
        serde_json::to_value(changed.steps).unwrap()
    );
    assert!(changed.after.model.brier > report.after.model.brier);
    assert!(matches!(
        calibration::evaluate_isotonic(
            &isotonic_config(),
            &replicated(block(91, 0.05, 0.95)),
            &adversarial,
        ),
        Err(Error::Chronology)
    ));
}

#[test]
fn isotonic_preserves_calibrated_support_and_bounds_pure_steps() {
    let test = block(200, 0.2, 0.8);
    let fit = replicated(block(0, 0.2, 0.8));
    let report = calibration::evaluate_isotonic(&isotonic_config(), &fit, &test).unwrap();
    assert_eq!(
        report.before.model.brier.to_bits(),
        report.after.model.brier.to_bits()
    );

    let mut pure = fit;
    for row in &mut pure.rows {
        row.outcome = row.model > 0.5;
    }
    let report = calibration::evaluate_isotonic(&isotonic_config(), &pure, &test).unwrap();
    let predictions: Vec<_> = report
        .after
        .isotonic
        .iter()
        .map(|step| step.low_probability)
        .collect();
    assert!(
        matches!(predictions.as_slice(), [low, high] if 0.0 < *low && low < high && *high < 1.0)
    );
}

#[test]
fn isotonic_schemas_reject_unknown_fields() {
    let mut config = serde_json::to_value(isotonic_config()).unwrap();
    config
        .as_object_mut()
        .unwrap()
        .insert("refit".into(), true.into());
    assert!(serde_json::from_value::<calibration::IsotonicConfig>(config).is_err());
    let report = calibration::evaluate_isotonic(
        &isotonic_config(),
        &replicated(block(0, 0.05, 0.95)),
        &block(200, 0.05, 0.95),
    )
    .unwrap();
    let mut report = serde_json::to_value(report).unwrap();
    report
        .get_mut("steps")
        .and_then(serde_json::Value::as_array_mut)
        .and_then(|steps| steps.first_mut())
        .and_then(serde_json::Value::as_object_mut)
        .unwrap()
        .insert("extra".into(), true.into());
    assert!(serde_json::from_value::<calibration::IsotonicReport>(report).is_err());
}

fn shifted(start: i64) -> Dataset {
    let mut data = block(start, 0.2, 0.8);
    for row in data.rows.iter_mut().take(25) {
        row.outcome = true;
    }
    data
}

#[test]
fn platt_recovers_an_intercept_and_improves_later_scores() {
    let report = calibration::evaluate_platt(&config(), &shifted(0), &shifted(200)).unwrap();
    assert!((report.slope - 0.5).abs() < 1e-10);
    assert!((report.intercept - 2.0_f64.ln()).abs() < 1e-10);
    assert!(!report.slope_at_bound);
    assert!(!report.intercept_at_bound);
    assert!((report.before.model.brier - 0.25).abs() < 1e-12);
    assert!((report.after.model.brier - 0.205).abs() < 1e-12);
    assert!(report.after.model.log_loss < report.before.model.log_loss);
    let temperature = calibration::evaluate(&config(), &shifted(0), &shifted(200)).unwrap();
    assert!(report.after.model.brier < temperature.after.model.brier);
}

#[test]
fn platt_preserves_identity_and_ignores_adversarial_test_rows() {
    let fit = block(0, 0.2, 0.8);
    let test = block(200, 0.2, 0.8);
    let report = calibration::evaluate_platt(&config(), &fit, &test).unwrap();
    assert_eq!(report.slope.to_bits(), 1.0_f64.to_bits());
    assert_eq!(report.intercept.to_bits(), 0.0_f64.to_bits());
    assert_eq!(
        report.before.model.brier.to_bits(),
        report.after.model.brier.to_bits()
    );

    let mut changed = test;
    for row in &mut changed.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let report = calibration::evaluate_platt(&config(), &shifted(0), &shifted(200)).unwrap();
    let adversarial = calibration::evaluate_platt(&config(), &shifted(0), &changed).unwrap();
    assert_eq!(report.slope.to_bits(), adversarial.slope.to_bits());
    assert_eq!(report.intercept.to_bits(), adversarial.intercept.to_bits());
    assert!(adversarial.after.model.brier > report.after.model.brier);
}

#[test]
fn platt_rejects_leakage_and_unidentified_inputs() {
    let test = shifted(200);
    for (fit, expected) in [
        (block(91, 0.2, 0.8), Error::Chronology),
        (block(0, 0.2, 0.2), Error::UnidentifiedPlatt),
        (block(0, 0.0, 0.8), Error::Probability),
    ] {
        assert_eq!(
            calibration::evaluate_platt(&config(), &fit, &test).unwrap_err(),
            expected
        );
    }
    let mut pure = shifted(0);
    for row in &mut pure.rows {
        row.outcome = true;
    }
    assert!(matches!(
        calibration::evaluate_platt(&config(), &pure, &test),
        Err(Error::UnidentifiedPlatt)
    ));
    assert!(matches!(
        calibration::evaluate_platt(&config(), &shifted(0), &shifted(199)),
        Err(Error::Chronology)
    ));
}

#[test]
fn platt_outputs_are_open_and_nondecreasing_even_at_bounds() {
    let test = block(200, f64::from_bits(1), 1.0 - f64::EPSILON / 2.0);
    let report = calibration::evaluate_platt(&config(), &shifted(0), &test).unwrap();
    let probabilities: Vec<_> = report
        .after
        .isotonic
        .iter()
        .map(|step| step.low_probability)
        .collect();
    assert!(
        matches!(probabilities.as_slice(), [low, high] if 0.0 < *low && low < high && *high < 1.0)
    );

    let report = calibration::evaluate_platt(&config(), &block(0, 0.8, 0.2), &test).unwrap();
    assert_eq!(report.slope.to_bits(), 0.0_f64.to_bits());
    assert!(report.slope_at_bound);
    assert_eq!(report.after.isotonic.len(), 1);
    let mut json = serde_json::to_value(report).unwrap();
    json.as_object_mut()
        .unwrap()
        .insert("extra".into(), true.into());
    assert!(serde_json::from_value::<calibration::PlattReport>(json).is_err());
}

fn beta_block(start: i64, size: usize, positives: [usize; 3]) -> Dataset {
    let rows = [0.25, 0.5, 0.75]
        .into_iter()
        .zip(positives)
        .flat_map(|(model, wins)| (0..size).map(move |index| (model, index < wins)))
        .zip(start..)
        .map(|((model, outcome), time)| Row {
            label_source: LabelSource::Synthetic,
            forecast_at_ms: time,
            settles_at_ms: time + 1,
            outcome,
            model,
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

#[test]
fn beta_recovers_asymmetry_and_improves_held_out_scores() {
    let fit = beta_block(0, 39, [3, 13, 27]);
    let test = beta_block(200, 39, [3, 13, 27]);
    let report = calibration::evaluate_beta(&config(), &fit, &test).unwrap();
    assert!((report.a - 2.0).abs() < 1e-8);
    assert!((report.b - 1.0).abs() < 1e-8);
    assert!(report.intercept.abs() < 1e-8);
    assert!((report.before.model.brier - 0.1891025641025641).abs() < 1e-12);
    let expected = [1.0 / 13.0, 1.0 / 3.0, 9.0 / 13.0];
    let expected_brier = expected.into_iter().map(|p| p * (1.0 - p)).sum::<f64>() / 3.0;
    assert!((report.after.model.brier - expected_brier).abs() < 1e-12);
    let control = calibration::evaluate(&config(), &fit, &test).unwrap();
    assert!(report.after.model.brier < control.after.model.brier);
    assert!(report.after.model.log_loss < control.after.model.log_loss);
}

#[test]
fn beta_preserves_identity_and_ignores_adversarial_test_rows() {
    let fit = beta_block(0, 12, [3, 6, 9]);
    let mut test = beta_block(200, 12, [3, 6, 9]);
    let report = calibration::evaluate_beta(&config(), &fit, &test).unwrap();
    assert_eq!(report.a.to_bits(), 1.0_f64.to_bits());
    assert_eq!(report.b.to_bits(), 1.0_f64.to_bits());
    assert_eq!(report.intercept.to_bits(), 0.0_f64.to_bits());
    assert_eq!(
        report.before.model.brier.to_bits(),
        report.after.model.brier.to_bits()
    );
    for row in &mut test.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let changed = calibration::evaluate_beta(&config(), &fit, &test).unwrap();
    assert_eq!(report.a.to_bits(), changed.a.to_bits());
    assert_eq!(report.b.to_bits(), changed.b.to_bits());
    assert_eq!(report.intercept.to_bits(), changed.intercept.to_bits());
}

#[test]
fn beta_rejects_leakage_invalid_forecasts_and_unidentified_fits() {
    let test = beta_block(200, 12, [3, 6, 9]);
    for (fit, expected) in [
        (beta_block(164, 12, [3, 6, 9]), Error::Chronology),
        (block(0, 0.0, 0.8), Error::Probability),
        (block(0, 0.2, 0.8), Error::UnidentifiedBeta),
        (beta_block(0, 12, [0, 0, 0]), Error::UnidentifiedBeta),
    ] {
        assert_eq!(
            calibration::evaluate_beta(&config(), &fit, &test).unwrap_err(),
            expected
        );
    }
    let fit = beta_block(0, 12, [3, 6, 9]);
    assert!(matches!(
        calibration::evaluate_beta(&config(), &fit, &beta_block(199, 12, [3, 6, 9])),
        Err(Error::Chronology)
    ));
}

#[test]
fn beta_outputs_stay_open_at_extremes_and_report_schema_is_strict() {
    let test = block(200, f64::from_bits(1), 1.0 - f64::EPSILON / 2.0);
    let fit = beta_block(0, 39, [3, 13, 27]);
    let report = calibration::evaluate_beta(&config(), &fit, &test).unwrap();
    let predictions: Vec<_> = report
        .after
        .isotonic
        .iter()
        .map(|step| step.low_probability)
        .collect();
    assert!(
        matches!(predictions.as_slice(), [low, high] if 0.0 < *low && low < high && *high < 1.0)
    );

    let mut json = serde_json::to_value(report).unwrap();
    json.as_object_mut()
        .unwrap()
        .insert("extra".into(), true.into());
    assert!(serde_json::from_value::<calibration::BetaReport>(json).is_err());

    let decreasing = beta_block(0, 12, [9, 6, 3]);
    let report = calibration::evaluate_beta(&config(), &decreasing, &test).unwrap();
    assert_eq!(report.a.to_bits(), 0.0_f64.to_bits());
    assert_eq!(report.b.to_bits(), 0.0_f64.to_bits());
    assert!(report.a_at_bound && report.b_at_bound);
}

fn online_config() -> calibration::OnlineConfig {
    calibration::OnlineConfig {
        split: config(),
        learning_rate: 1.0,
        retention: 0.9,
    }
}

fn settled_batch(start: i64, settlement: i64, low: f64, high: f64) -> Dataset {
    let mut batch = block(start, low, high);
    for row in &mut batch.rows {
        row.settles_at_ms = settlement;
    }
    batch
}

#[test]
fn online_gradient_improves_brier_and_preserves_identity() {
    let cfg = online_config();
    let fit = settled_batch(0, 100, 0.05, 0.95);
    let test = block(200, 0.05, 0.95);
    let report = calibration::evaluate_online(&cfg, &fit, &test).unwrap();
    let x = 19.0_f64.ln();
    let expected = 1.0 - 0.15 * x / (1.0 + x * x);
    assert!((report.slope - expected).abs() < 1e-12);
    assert!(report.intercept.abs() < 1e-12);
    assert_eq!(report.updates, 1);
    assert!((report.before.model.brier - 0.1825).abs() < 1e-12);
    assert!((report.after.model.brier - 0.180509451163796).abs() < 1e-12);
    assert!(report.after.model.log_loss < report.before.model.log_loss);

    let fit = settled_batch(0, 100, 0.2, 0.8);
    let test = block(200, 0.2, 0.8);
    let report = calibration::evaluate_online(&cfg, &fit, &test).unwrap();
    assert_eq!(report.slope, 1.0);
    assert_eq!(report.intercept, 0.0);
    assert_eq!(report.before.model.brier, report.after.model.brier);
}

#[test]
fn online_forgetting_and_tied_settlements_are_deterministic() {
    let test = block(200, f64::from_bits(1), 1.0 - f64::EPSILON / 2.0);
    let mut fit = settled_batch(0, 151, 0.05, 0.95);
    // Forecasts arrive in one order but labels become available in another.
    fit.rows.extend(settled_batch(50, 150, 0.2, 0.8).rows);
    fit.rows.sort_by_key(|row| row.forecast_at_ms);
    let mut cfg = online_config();
    let recent = calibration::evaluate_online(&cfg, &fit, &test).unwrap();
    assert_eq!(recent.updates, 2);
    assert!(recent.slope < 1.0);
    cfg.retention = 0.0;
    let forgotten = calibration::evaluate_online(&cfg, &fit, &test).unwrap();
    let last =
        calibration::evaluate_online(&cfg, &settled_batch(0, 151, 0.05, 0.95), &test).unwrap();
    assert_eq!(forgotten.slope.to_bits(), last.slope.to_bits());
    let probabilities: Vec<_> = recent
        .after
        .isotonic
        .iter()
        .map(|step| step.low_probability)
        .collect();
    assert!(matches!(probabilities.as_slice(), [lo, hi] if 0.0 < *lo && lo < hi && *hi < 1.0));

    let mut reversed = settled_batch(0, 151, 0.05, 0.95);
    reversed.rows.reverse();
    for row in &mut reversed.rows {
        row.forecast_at_ms = 0;
    }
    let reordered = calibration::evaluate_online(&cfg, &reversed, &test).unwrap();
    assert_eq!(reordered.slope.to_bits(), last.slope.to_bits());
    assert_eq!(reordered.intercept.to_bits(), last.intercept.to_bits());
}

#[test]
fn online_rejects_leakage_and_unknown_fields() {
    let mut cfg = online_config();
    let mut fit = settled_batch(0, 100, 0.05, 0.95);
    let test = block(200, 0.05, 0.95);
    let original = calibration::evaluate_online(&cfg, &fit, &test).unwrap();
    let mut adversarial = test.clone();
    for row in &mut adversarial.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let changed = calibration::evaluate_online(&cfg, &fit, &adversarial).unwrap();
    assert_eq!(original.slope.to_bits(), changed.slope.to_bits());
    assert_eq!(original.intercept.to_bits(), changed.intercept.to_bits());

    let mut report = serde_json::to_value(original).unwrap();
    report
        .as_object_mut()
        .unwrap()
        .insert("live".into(), true.into());
    assert!(serde_json::from_value::<calibration::OnlineReport>(report).is_err());
    let mut declaration = serde_json::to_value(&cfg).unwrap();
    declaration
        .as_object_mut()
        .unwrap()
        .insert("refit".into(), true.into());
    assert!(serde_json::from_value::<calibration::OnlineConfig>(declaration).is_err());
    cfg.retention = f64::NAN;
    assert!(matches!(
        calibration::evaluate_online(&cfg, &fit, &test),
        Err(Error::OnlineParameters)
    ));
    cfg = online_config();
    cfg.learning_rate = 0.0;
    assert!(matches!(
        calibration::evaluate_online(&cfg, &fit, &test),
        Err(Error::OnlineParameters)
    ));
    cfg = online_config();
    let mut empty = fit.clone();
    empty.rows.clear();
    assert!(matches!(
        calibration::evaluate_online(&cfg, &empty, &test),
        Err(Error::EmptyOnlineFit)
    ));
    fit.rows.first_mut().unwrap().settles_at_ms = cfg.split.cutoff_ms;
    assert!(matches!(
        calibration::evaluate_online(&cfg, &fit, &test),
        Err(Error::Chronology)
    ));
}

fn study() -> calibration::Study {
    calibration::Study {
        validation: glitch_stats::validation::Config {
            groups: 3,
            test_groups: 1,
            initial_train_groups: 1,
            embargo_ms: 20,
            max_label_horizon_ms: 20,
        },
        scoring: config().scoring,
        paired_hac_lags: None,
        reliability_hac_lags: None,
        platt_coefficient_hac_lags: None,
        variants: vec![
            calibration::Variant::Temperature {},
            calibration::Variant::Isotonic {
                min_rows_per_step: 200,
            },
            calibration::Variant::Platt {},
        ],
    }
}

fn study_data() -> Dataset {
    let mut data = block(0, 0.1, 0.9);
    data.rows.extend(block(200, 0.1, 0.9).rows);
    data.rows.extend(block(400, 0.1, 0.9).rows);
    // This earlier forecast settles on the first evaluation timestamp.
    data.rows.get_mut(99).unwrap().settles_at_ms = 200;
    data.rows.get_mut(99).unwrap().forecast_at_ms = 199;
    data
}

#[test]
#[allow(clippy::panic)] // Unexpected trial outcomes should fail with context.
fn study_keeps_all_trials_and_scores_only_fold_rows() {
    let ledger = calibration::evaluate_study(&study(), &study_data()).unwrap();
    assert_eq!(ledger.folds.len(), 2);
    let first = ledger.folds.first().unwrap();
    assert_eq!(
        (first.cutoff_ms, first.fit_rows, first.test_rows),
        (200, 99, 100)
    );
    let [
        calibration::Trial::Temperature(report),
        calibration::Trial::Failed { reason },
        calibration::Trial::Platt(_),
    ] = first.trials.as_slice()
    else {
        panic!("expected successful temperature and Platt trials around an isotonic rejection");
    };
    assert!(reason.contains("below the declared minimum"));
    assert_eq!(report.before.row_count, 100);
    assert_eq!(report.after.row_count, 100);
    assert!((report.before.model.brier - 0.17).abs() < 1e-12);
    assert!(report.after.model.brier < report.before.model.brier);
    let second = ledger.folds.last().unwrap();
    assert_eq!(
        (second.cutoff_ms, second.fit_rows, second.test_rows),
        (400, 200, 100)
    );
    assert_eq!(second.trials.len(), 3);
    let encoded = serde_json::to_value(&ledger).unwrap();
    assert!(serde_json::from_value::<calibration::Ledger>(encoded).is_ok());
}

#[test]
#[allow(clippy::panic)] // Unexpected trial outcomes should fail with context.
fn study_cannot_fit_on_purged_or_current_test_forecasts() {
    let mut data = study_data();
    let run = |data: &Dataset| {
        let ledger = calibration::evaluate_study(&study(), data).unwrap();
        let Some(calibration::Trial::Temperature(report)) =
            ledger.folds.first().unwrap().trials.first()
        else {
            panic!("expected temperature trial");
        };
        (report.slope.to_bits(), report.after.model.brier.to_bits())
    };
    let (slope, score) = run(&data);
    for row in data.rows.iter_mut().skip(99).take(101) {
        row.model = 0.999;
        row.outcome = !row.outcome;
    }
    let (adversarial_slope, adversarial_score) = run(&data);
    assert_eq!(slope, adversarial_slope);
    assert_ne!(score, adversarial_score);
}

fn add_unknown_field(value: &mut serde_json::Value, path: &str) {
    value
        .pointer_mut(path)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), true.into());
}

#[test]
fn study_rejects_bad_declarations_and_timeline() {
    let mut declaration = study();
    declaration
        .variants
        .push(calibration::Variant::Temperature {});
    assert!(calibration::evaluate_study(&declaration, &study_data()).is_err());
    declaration.variants.clear();
    assert!(calibration::evaluate_study(&declaration, &study_data()).is_err());

    let mut data = study_data();
    data.rows.get_mut(99).unwrap().forecast_at_ms = -1;
    assert!(calibration::evaluate_study(&study(), &data).is_err());

    let mut encoded = serde_json::to_value(study()).unwrap();
    add_unknown_field(&mut encoded, "/variants/0");
    assert!(serde_json::from_value::<calibration::Study>(encoded).is_err());
    let mut encoded = serde_json::to_value(study()).unwrap();
    add_unknown_field(&mut encoded, "");
    assert!(serde_json::from_value::<calibration::Study>(encoded).is_err());
}

#[test]
fn study_records_empty_fit_and_runs_later_folds() {
    let mut declaration = study();
    declaration.variants = vec![
        calibration::Variant::Beta {},
        calibration::Variant::Online {
            learning_rate: 0.5,
            retention: 0.8,
        },
    ];
    let mut data = study_data();
    for row in data.rows.iter_mut().take(100) {
        row.forecast_at_ms = 190;
        row.settles_at_ms = 200;
    }
    let ledger = calibration::evaluate_study(&declaration, &data).unwrap();
    let first = ledger.folds.first().unwrap();
    assert_eq!(first.fit_rows, 0);
    assert!(matches!(
        first.trials.as_slice(),
        [
            calibration::Trial::Failed { .. },
            calibration::Trial::Failed { .. }
        ]
    ));
    let second = ledger.folds.last().unwrap();
    // Two distinct forecast values cannot identify beta. Online still scores the fold.
    assert!(matches!(
        second.trials.as_slice(),
        [
            calibration::Trial::Failed { .. },
            calibration::Trial::Online(_)
        ]
    ));
    let mut encoded = serde_json::to_value(&ledger).unwrap();
    add_unknown_field(&mut encoded, "/folds/0");
    assert!(serde_json::from_value::<calibration::Ledger>(encoded).is_err());
    let mut encoded = serde_json::to_value(&ledger).unwrap();
    add_unknown_field(&mut encoded, "/folds/0/trials/0/failed");
    assert!(serde_json::from_value::<calibration::Ledger>(encoded).is_err());
}

const DAY_MS: i64 = 86_400_000;

#[test]
fn paired_hac_matches_hand_calculated_daily_covariance() {
    let fit = block(0, 0.05, 0.95);
    let mut test = block(200, 0.05, 0.95);
    test.rows.truncate(30);
    for (day, row) in test.rows.iter_mut().enumerate() {
        row.forecast_at_ms = (day as i64 + 1) * DAY_MS;
        row.settles_at_ms = row.forecast_at_ms + 10;
        row.outcome = day < 15;
    }
    let mut cfg = config();
    cfg.paired_hac_lags = std::num::NonZeroUsize::new(1);
    let report = calibration::evaluate(&cfg, &fit, &test).unwrap();
    let paired = report.paired.unwrap();
    assert_eq!(paired.observed_days, 30);
    assert_eq!(paired.span_days, 30);
    assert!(
        (paired.brier.mean_difference - (report.after.model.brier - report.before.model.brier))
            .abs()
            < 1e-12
    );
    assert!(
        (paired.log_loss.mean_difference
            - (report.after.model.log_loss - report.before.model.log_loss))
            .abs()
            < 1e-12
    );
    for (loss, correct, wrong) in [
        (
            paired.brier,
            0.2_f64.powi(2) - 0.05_f64.powi(2),
            0.8_f64.powi(2) - 0.95_f64.powi(2),
        ),
        (
            paired.log_loss,
            (0.95_f64 / 0.8).ln(),
            (0.05_f64 / 0.2).ln(),
        ),
    ] {
        let mean = (correct + wrong) / 2.0;
        // Two constant runs of 15 days give 28 same-sign and one opposite-sign
        // adjacent cross-products. The lag-one Bartlett weight is 1/2.
        let margin = 1.959_963_984_540_054 * 57.0_f64.sqrt() * (correct - wrong).abs() / 60.0;
        let interval = loss.interval_95.unwrap();
        assert!((loss.mean_difference - mean).abs() < 1e-12);
        assert!((interval.lower - (mean - margin)).abs() < 1e-12);
        assert!((interval.upper - (mean + margin)).abs() < 1e-12);
    }

    let identity = calibration::evaluate(&cfg, &block(0, 0.2, 0.8), &test)
        .unwrap()
        .paired
        .unwrap();
    assert_eq!(identity.brier.mean_difference.to_bits(), 0.0_f64.to_bits());
    assert_eq!(
        identity.log_loss.mean_difference.to_bits(),
        0.0_f64.to_bits()
    );
    assert!(identity.brier.interval_95.is_none());
    assert!(identity.log_loss.interval_95.is_none());

    let first = test.rows.first().unwrap().clone();
    test.rows.insert(0, first);
    let uneven = calibration::evaluate(&cfg, &fit, &test)
        .unwrap()
        .paired
        .unwrap();
    let correct = 0.2_f64.powi(2) - 0.05_f64.powi(2);
    let wrong = 0.8_f64.powi(2) - 0.95_f64.powi(2);
    assert!((uneven.brier.mean_difference - (15.0 * correct + 16.0 * wrong) / 31.0).abs() < 1e-12);
    assert_eq!(uneven.observed_days, 30);
    assert!(uneven.brier.interval_95.is_some());

    test.rows.pop();
    let sparse = calibration::evaluate(&cfg, &fit, &test)
        .unwrap()
        .paired
        .unwrap();
    assert_eq!(sparse.observed_days, 29);
    assert!(sparse.brier.interval_95.is_none());
    assert!(sparse.log_loss.interval_95.is_none());
}

#[test]
#[allow(clippy::indexing_slicing)] // The fixture declares the expected JSON structure.
fn paired_study_retains_points_and_disallows_gaps_and_unknown_settings() {
    let mut declaration = study();
    declaration.paired_hac_lags = std::num::NonZeroUsize::new(1);
    declaration.reliability_hac_lags = std::num::NonZeroUsize::new(1);
    let mut data = study_data();
    for (index, row) in data.rows.iter_mut().enumerate() {
        let gap = i64::from(index >= 150);
        row.forecast_at_ms = (index as i64 + gap) * DAY_MS;
        row.settles_at_ms = row.forecast_at_ms + 10;
    }
    let ledger = calibration::evaluate_study(&declaration, &data).unwrap();
    let mut encoded = serde_json::to_value(&ledger).unwrap();
    let first = &encoded["folds"][0]["trials"][0]["temperature"]["paired"];
    assert_eq!(first["observed_days"], 100);
    assert_eq!(first["span_days"], 101);
    assert!(first["brier"]["interval_95"].is_null());
    let second = &encoded["folds"][1]["trials"][0]["temperature"]["paired"];
    assert!(second["brier"]["interval_95"].is_object());
    assert!(second["log_loss"]["interval_95"].is_object());
    let uncertainty =
        &encoded["folds"][1]["trials"][0]["temperature"]["before"]["bins"][0]["uncertainty"];
    assert_eq!(uncertainty["observed_days"], 50);
    assert!(uncertainty["interval_95"].is_object());

    add_unknown_field(
        &mut encoded,
        "/folds/1/trials/0/temperature/paired/brier/interval_95",
    );
    assert!(serde_json::from_value::<calibration::Ledger>(encoded).is_err());

    let mut encoded = serde_json::to_value(&declaration).unwrap();
    encoded["paired_hac_lags"] = 0.into();
    assert!(serde_json::from_value::<calibration::Study>(encoded).is_err());
}

#[test]
#[allow(clippy::indexing_slicing)]
fn reliability_uses_test_day_covariance_and_calibrated_bin_membership() {
    let fit = block(0, 0.05, 0.95);
    let mut test = block(200, 0.05, 0.95);
    test.rows.truncate(30);
    for (day, row) in test.rows.iter_mut().enumerate() {
        row.forecast_at_ms = (day as i64 + 1) * DAY_MS;
        row.settles_at_ms = row.forecast_at_ms + 10;
        row.outcome = day < 15;
    }
    let mut cfg = config();
    let default = calibration::evaluate(&cfg, &fit, &test).unwrap();
    assert!(
        serde_json::to_value(default).unwrap()["before"]["bins"][0]
            .get("uncertainty")
            .is_none()
    );

    cfg.reliability_hac_lags = std::num::NonZeroUsize::new(1);
    let report = calibration::evaluate(&cfg, &fit, &test).unwrap();
    assert_ne!(
        report.before.bins[0].bin_index,
        report.after.bins[0].bin_index
    );
    for bin in [&report.before.bins[0], &report.after.bins[0]] {
        let uncertainty = bin.uncertainty.as_ref().unwrap();
        assert_eq!(uncertainty.observed_days, 30);
        assert_eq!(uncertainty.span_days, 30);
        let interval = uncertainty.interval_95.unwrap();
        // Thirty residuals of magnitude 1/2, plus 27 net lag-one products.
        let margin = 1.959_963_984_540_054 * 57.0_f64.sqrt() / 60.0;
        assert!((interval.lower - (0.5 - margin)).abs() < 1e-12);
        assert!((interval.upper - (0.5 + margin)).abs() < 1e-12);
    }

    test.rows[15].model = 0.95;
    let sparse = calibration::evaluate(&cfg, &fit, &test).unwrap();
    let bin = &sparse.before.bins[0];
    assert_eq!(bin.count, 29);
    let uncertainty = bin.uncertainty.as_ref().unwrap();
    assert_eq!(uncertainty.observed_days, 29);
    assert_eq!(uncertainty.span_days, 30);
    assert!(uncertainty.interval_95.is_none());

    let mut encoded = serde_json::to_value(report).unwrap();
    add_unknown_field(&mut encoded, "/before/bins/0/uncertainty/interval_95");
    assert!(serde_json::from_value::<calibration::Report>(encoded).is_err());
    let mut encoded = serde_json::to_value(cfg).unwrap();
    encoded["reliability_hac_lags"] = 0.into();
    assert!(serde_json::from_value::<Config>(encoded).is_err());
}

const COEFFICIENT_DAY_MS: i64 = 86_400_000;

fn coefficient_fit() -> Dataset {
    let mut fit = block(0, 0.2, 0.8);
    fit.rows = (0..32)
        .flat_map(|day| {
            (0..10).map(move |i| Row {
                outcome: if i < 5 {
                    i < if day % 4 < 2 { 0 } else { 2 }
                } else {
                    i - 5 < if day % 2 == 0 { 3 } else { 5 }
                },
                model: if i < 5 { 0.2 } else { 0.8 },
                forecast_at_ms: day * COEFFICIENT_DAY_MS + i,
                settles_at_ms: day * COEFFICIENT_DAY_MS + i + 1,
                label_source: LabelSource::Synthetic,
                market_mid: None,
                market_ask: None,
                normal_scenario: None,
            })
        })
        .collect();
    fit
}

#[test]
fn platt_coefficient_intervals_use_only_earlier_fit_days() {
    let mut fit = coefficient_fit();
    let mut cfg = config();
    cfg.cutoff_ms = 32 * COEFFICIENT_DAY_MS;
    cfg.platt_coefficient_hac_lags = std::num::NonZeroUsize::new(1);
    let mut test = block(cfg.cutoff_ms, 0.05, 0.95);
    let result = calibration::evaluate_platt(&cfg, &fit, &test).unwrap();
    let uncertainty = result.coefficient_uncertainty.unwrap();
    assert_eq!((uncertainty.observed_days, uncertainty.span_days), (32, 32));
    let slope = uncertainty.slope_95.unwrap();
    let intercept = uncertainty.intercept_95.unwrap();
    // At identity the Hessian is diagonal. For both daily residual series
    // the sum of squares is 64 and the lag-1 cross-products are −32
    // for slope and −28 for intercept. Lag 1 has Bartlett weight 1/2.
    let x = 4.0_f64.ln();
    let weight = 320.0 * 0.16;
    let z = 1.959_963_984_540_054;
    assert!((slope.upper - (1.0 + z * 32.0_f64.sqrt() / (weight * x))).abs() < 1e-12);
    assert!((slope.lower - (1.0 - z * 32.0_f64.sqrt() / (weight * x))).abs() < 1e-12);
    assert!((intercept.upper - z * 6.0 / weight).abs() < 1e-12);
    assert!((intercept.lower + z * 6.0 / weight).abs() < 1e-12);

    for row in &mut test.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let changed = calibration::evaluate_platt(&cfg, &fit, &test).unwrap();
    assert_eq!(
        serde_json::to_value(changed.coefficient_uncertainty.unwrap()).unwrap(),
        serde_json::to_value(uncertainty).unwrap()
    );

    fit.rows
        .retain(|row| row.forecast_at_ms / COEFFICIENT_DAY_MS != 12);
    let gapped = calibration::evaluate_platt(&cfg, &fit, &test)
        .unwrap()
        .coefficient_uncertainty
        .unwrap();
    assert_eq!((gapped.observed_days, gapped.span_days), (31, 32));
    assert!(gapped.slope_95.is_none() && gapped.intercept_95.is_none());
}

#[test]
fn platt_coefficient_intervals_are_withheld_at_a_bound() {
    let mut fit = coefficient_fit();
    for row in &mut fit.rows {
        row.outcome = !row.outcome;
    }
    let mut cfg = config();
    cfg.cutoff_ms = 32 * COEFFICIENT_DAY_MS;
    cfg.platt_coefficient_hac_lags = std::num::NonZeroUsize::new(1);
    let result = calibration::evaluate_platt(&cfg, &fit, &block(cfg.cutoff_ms, 0.8, 0.2)).unwrap();
    assert!(result.slope_at_bound);
    let uncertainty = result.coefficient_uncertainty.unwrap();
    assert_eq!((uncertainty.observed_days, uncertainty.span_days), (32, 32));
    assert!(uncertainty.slope_95.is_none() && uncertainty.intercept_95.is_none());
}

#[test]
fn study_propagates_declared_platt_intervals_and_keeps_strict_schema() {
    let mut declaration = study();
    declaration.platt_coefficient_hac_lags = std::num::NonZeroUsize::new(1);
    let ledger = calibration::evaluate_study(&declaration, &study_data()).unwrap();
    let reports: Vec<_> = ledger
        .folds
        .iter()
        .flat_map(|fold| &fold.trials)
        .filter_map(|trial| match trial {
            calibration::Trial::Platt(report) => report.coefficient_uncertainty.as_ref(),
            _ => None,
        })
        .collect();
    assert!(!reports.is_empty());
    assert!(reports.iter().all(|report| report.hac_lags.get() == 1));
    let mut invalid = serde_json::to_value(reports.first().unwrap()).unwrap();
    invalid
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), true.into());
    assert!(serde_json::from_value::<calibration::PlattCoefficientUncertainty>(invalid).is_err());
}

fn expiry() -> calibration::ExpiryConfig {
    calibration::ExpiryConfig {
        upper_bounds_ms: vec![60],
        min_fit_rows: 20.try_into().unwrap(),
        pooled_prior_rows: 100.try_into().unwrap(),
        coefficient_hac_lags: 1.try_into().unwrap(),
    }
}

fn expiry_input(data: &Dataset) -> Vec<calibration::Expiry> {
    data.rows
        .iter()
        .enumerate()
        .map(|(index, row)| calibration::Expiry {
            known_at_ms: row.forecast_at_ms,
            scheduled_at_ms: row.forecast_at_ms + if index < 50 { 60 } else { 61 },
        })
        .collect()
}

#[test]
fn expiry_fits_only_earlier_rows_and_declares_pooled_fallbacks() {
    let fit = block(0, 0.05, 0.95);
    let mut test = block(200, 0.05, 0.95);
    let fit_expiry = expiry_input(&fit);
    let test_expiry = expiry_input(&test);
    let report = calibration::evaluate_expiry_platt(
        &config(),
        &expiry(),
        (&fit, &fit_expiry),
        (&test, &test_expiry),
    )
    .unwrap();
    assert!(report.after.model.brier < report.before.model.brier);
    for bucket in &report.buckets {
        assert_eq!(bucket.fit_rows, 50);
        assert_eq!(bucket.test_rows, 50);
        assert!(bucket.local.is_none());
        assert_eq!(
            bucket.applied.slope.to_bits(),
            report.pooled.slope.to_bits()
        );
    }
    for row in &mut test.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let adversarial = calibration::evaluate_expiry_platt(
        &config(),
        &expiry(),
        (&fit, &fit_expiry),
        (&test, &test_expiry),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(report.buckets).unwrap(),
        serde_json::to_value(adversarial.buckets).unwrap()
    );
}

#[test]
fn expiry_rejects_unavailable_metadata_and_invalid_boundaries() {
    let fit = block(0, 0.05, 0.95);
    let test = block(200, 0.05, 0.95);
    let mut fit_expiry = expiry_input(&fit);
    let test_expiry = expiry_input(&test);
    let mut declaration = expiry();
    declaration.upper_bounds_ms = vec![60, 60];
    assert!(matches!(
        calibration::evaluate_expiry_platt(
            &config(),
            &declaration,
            (&fit, &fit_expiry),
            (&test, &test_expiry),
        ),
        Err(Error::ExpiryBounds)
    ));
    fit_expiry.first_mut().unwrap().known_at_ms = 1;
    assert!(matches!(
        calibration::evaluate_expiry_platt(
            &config(),
            &expiry(),
            (&fit, &fit_expiry),
            (&test, &test_expiry),
        ),
        Err(Error::ExpiryMetadata)
    ));
}

#[test]
fn expiry_blends_local_maps_and_scores_all_rows() {
    let mut fit = block(0, 0.05, 0.95);
    fit.rows.extend(block(100, 0.2, 0.8).rows);
    let mut test = block(300, 0.05, 0.95);
    test.rows.extend(block(400, 0.2, 0.8).rows);
    let mut cfg = config();
    cfg.cutoff_ms = 300;
    let schedule = |data: &Dataset| {
        data.rows
            .chunks(100)
            .enumerate()
            .flat_map(|(group, rows)| {
                rows.iter().map(move |row| calibration::Expiry {
                    known_at_ms: row.forecast_at_ms,
                    scheduled_at_ms: row.forecast_at_ms + 5 + group as i64,
                })
            })
            .collect::<Vec<_>>()
    };
    let mut declaration = expiry();
    declaration.upper_bounds_ms = vec![5, 6];
    let report = calibration::evaluate_expiry_platt(
        &cfg,
        &declaration,
        (&fit, &schedule(&fit)),
        (&test, &schedule(&test)),
    )
    .unwrap();
    let mut manual = test.clone();
    for (bucket, rows) in report.buckets.iter().zip(manual.rows.chunks_mut(100)) {
        let local = bucket.local.as_ref().unwrap();
        assert_eq!(bucket.local_weight.to_bits(), 0.5_f64.to_bits());
        assert!((bucket.applied.slope - 0.5 * (local.slope + report.pooled.slope)).abs() < 1e-12);
        assert!(
            bucket
                .local_uncertainty
                .as_ref()
                .unwrap()
                .slope_95
                .is_none()
        );
        for row in rows {
            let logit = (row.model / (1.0 - row.model)).ln();
            row.model =
                1.0 / (1.0 + (-(bucket.applied.slope * logit + bucket.applied.intercept)).exp());
        }
    }
    let empty = report.buckets.last().unwrap();
    assert_eq!((empty.fit_rows, empty.test_rows), (0, 0));
    assert!(empty.local.is_none());
    let expected = scoring::evaluate(&cfg.scoring, &manual).unwrap();
    assert!((report.after.model.brier - expected.model.brier).abs() < 1e-12);
    assert!(report.after.model.brier < report.before.model.brier);
}

#[test]
fn expiry_trials_use_the_purged_fold_and_retain_missing_metadata_as_failures() {
    let data = study_data();
    let mut study = study();
    study
        .variants
        .push(calibration::Variant::ExpiryPlatt { config: expiry() });
    let missing = calibration::evaluate_study(&study, &data).unwrap();
    let all =
        calibration::evaluate_study_with_expiries(&study, &data, &expiry_input(&data)).unwrap();
    assert_eq!(all.folds.len(), 2);
    for (fold, missing_fold) in all.folds.iter().zip(missing.folds) {
        assert!(matches!(
            missing_fold.trials.last(),
            Some(calibration::Trial::Failed { .. })
        ));
        let report = fold
            .trials
            .last()
            .and_then(|trial| match trial {
                calibration::Trial::ExpiryPlatt(report) => Some(report),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            fold.fit_rows,
            report
                .buckets
                .iter()
                .map(|bucket| bucket.fit_rows)
                .sum::<usize>()
        );
        assert_eq!(
            fold.test_rows,
            report
                .buckets
                .iter()
                .map(|bucket| bucket.test_rows)
                .sum::<usize>()
        );
    }
    assert_eq!(all.folds.first().unwrap().fit_rows, 99);
    let mut invalid = serde_json::to_value(expiry()).unwrap();
    invalid
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), true.into());
    assert!(serde_json::from_value::<calibration::ExpiryConfig>(invalid).is_err());
}

#[test]
fn expiry_local_intervals_and_identity_use_fit_days() {
    let fit = coefficient_fit();
    let mut cfg = config();
    cfg.cutoff_ms = 32 * COEFFICIENT_DAY_MS;
    let mut test = block(cfg.cutoff_ms, 0.2, 0.8);
    let known_schedule = |data: &Dataset| {
        data.rows
            .iter()
            .map(|row| calibration::Expiry {
                known_at_ms: row.forecast_at_ms,
                scheduled_at_ms: row.forecast_at_ms + 1,
            })
            .collect::<Vec<_>>()
    };
    let fit_schedule = known_schedule(&fit);
    let test_schedule = known_schedule(&test);
    let report = calibration::evaluate_expiry_platt(
        &cfg,
        &expiry(),
        (&fit, &fit_schedule),
        (&test, &test_schedule),
    )
    .unwrap();
    let bucket = report.buckets.first().unwrap();
    let uncertainty = bucket.local_uncertainty.as_ref().unwrap();
    assert_eq!(uncertainty.observed_days, 32);
    assert!(uncertainty.slope_95.is_some() && uncertainty.intercept_95.is_some());
    assert_eq!(
        report.before.model.brier.to_bits(),
        report.after.model.brier.to_bits()
    );
    for row in &mut test.rows {
        row.outcome = !row.outcome;
        row.model = 0.99;
    }
    let hostile = calibration::evaluate_expiry_platt(
        &cfg,
        &expiry(),
        (&fit, &fit_schedule),
        (&test, &test_schedule),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(report.buckets).unwrap(),
        serde_json::to_value(&hostile.buckets).unwrap()
    );
    let mut encoded = serde_json::to_value(hostile).unwrap();
    add_unknown_field(&mut encoded, "/buckets/0/applied");
    assert!(serde_json::from_value::<calibration::ExpiryReport>(encoded).is_err());
}
