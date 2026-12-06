#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::float_arithmetic,
    clippy::disallowed_types
)]

use glitch_stats::scoring::{Config, Dataset, LabelSource, Row, ScoreError, evaluate};

fn dataset(forecasts: &[(f64, bool)]) -> Dataset {
    Dataset {
        label_source: LabelSource::HyperliquidProxy,
        rows: forecasts
            .iter()
            .enumerate()
            .map(|(i, &(p, outcome))| Row {
                label_source: LabelSource::HyperliquidProxy,
                forecast_at_ms: i as i64 + 1,
                settles_at_ms: i as i64 + 100,
                outcome,
                model: p,
                market_mid: None,
                market_ask: None,
                normal_scenario: None,
            })
            .collect(),
    }
}

fn config() -> Config {
    Config {
        label_source: LabelSource::HyperliquidProxy,
        base_rate: 0.25,
        base_rate_known_at_ms: 0,
        bins: 2,
    }
}

fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
}

#[test]
fn score_accounting_on_identical_rows() {
    let report = evaluate(
        &config(),
        &dataset(&[(0.125, false), (0.375, true), (0.75, true)]),
    )
    .unwrap();
    near(report.model.brier, 0.15625);
    near(
        report.model.log_loss,
        -(0.875_f64.ln() + 0.375_f64.ln() + 0.75_f64.ln()) / 3.0,
    );
    near(report.baselines.half.brier, 0.25);
    near(report.baselines.half.brier_skill.unwrap(), 0.375);
    near(report.baselines.base_rate.brier, 19.0 / 48.0);
    assert!(report.baselines.market_mid.is_none());
    let m = report.murphy;
    near(m.binned_brier, 0.22916666666666666);
    near(m.reliability, 0.0625);
    near(m.resolution, 1.0 / 18.0);
    near(m.uncertainty, 2.0 / 9.0);
    near(m.reliability - m.resolution + m.uncertainty, m.binned_brier);
    near(report.ece, 0.25);
}

#[test]
fn endpoints_are_clipped_for_log_loss_only() {
    let report = evaluate(&config(), &dataset(&[(0.0, true), (1.0, false)])).unwrap();
    near(report.model.brier, 1.0);
    near(
        report.model.log_loss,
        -(1e-6_f64.ln() + (1.0_f64 - (1.0 - 1e-6)).ln()) / 2.0,
    );
    let perfect = evaluate(&config(), &dataset(&[(0.0, false), (1.0, true)])).unwrap();
    near(perfect.model.brier, 0.0);
    near(perfect.model.log_loss, -(1.0_f64 - 1e-6).ln());
}

#[test]
fn truthful_probabilities_win_on_balanced_bernoulli_simulations() {
    // Enumerate each equiprobable draw, so the simulated mean equals the expectation.
    for successes in 1..16 {
        let truth = f64::from(successes) / 16.0;
        for distortion in [truth * 0.5, (1.0 + truth) * 0.5] {
            let sample = |p| {
                (0..16)
                    .map(|draw| (p, draw < successes))
                    .collect::<Vec<_>>()
            };
            let honest = evaluate(&config(), &dataset(&sample(truth))).unwrap().model;
            let distorted = evaluate(&config(), &dataset(&sample(distortion)))
                .unwrap()
                .model;
            assert!(honest.brier < distorted.brier);
            assert!(honest.log_loss < distorted.log_loss);
        }
    }
}

#[test]
fn source_timing_and_probability_errors_fail_closed() {
    let mut data = dataset(&[(0.5, true)]);
    let mut wrong = config();
    wrong.label_source = LabelSource::PolymarketSettlement;
    assert_eq!(
        evaluate(&wrong, &data).unwrap_err(),
        ScoreError::LabelSource
    );
    data.label_source = wrong.label_source;
    assert_eq!(
        evaluate(&wrong, &data).unwrap_err(),
        ScoreError::LabelSource
    );
    data.label_source = LabelSource::HyperliquidProxy;
    for invalid in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
        data.rows.first_mut().unwrap().model = invalid;
        assert_eq!(
            evaluate(&config(), &data).unwrap_err(),
            ScoreError::Probability
        );
    }
    let row = data.rows.first_mut().unwrap();
    row.model = 0.5;
    row.forecast_at_ms = row.settles_at_ms;
    assert_eq!(
        evaluate(&config(), &data).unwrap_err(),
        ScoreError::Chronology
    );
}

#[test]
fn pav_pools_reversals_and_ties_and_reports_baselines_on_full_rows() {
    let mut data = dataset(&[(0.1, true), (0.2, false), (0.2, false), (0.9, true)]);
    for row in &mut data.rows {
        row.market_mid = Some(0.5);
        row.market_ask = Some(0.6);
        row.normal_scenario = Some(0.7);
    }
    let report = evaluate(&config(), &data).unwrap();
    assert_eq!(report.isotonic.len(), 2);
    let pooled = report.isotonic.first().unwrap();
    assert_eq!(pooled.count, 3);
    near(pooled.low_probability, 0.1);
    near(pooled.high_probability, 0.2);
    near(pooled.observed_rate, 1.0 / 3.0);
    near(report.baselines.market_mid.unwrap().brier, 0.25);
    near(report.baselines.market_ask.unwrap().brier, 0.26);
    near(report.baselines.normal_scenario.unwrap().brier, 0.29);
    data.rows.last_mut().unwrap().market_ask = None;
    assert_eq!(
        evaluate(&config(), &data).unwrap_err(),
        ScoreError::IncompleteBaseline
    );
}

#[test]
fn report_json_preserves_float_bits_and_schemas_reject_unknown_fields() {
    use glitch_stats::scoring::Report;
    let data = dataset(&[(0.12345678901234567, false), (0.9, true)]);
    let report = evaluate(&config(), &data).unwrap();
    let mut json = serde_json::to_value(&report).unwrap();
    let restored: Report = serde_json::from_str(&json.to_string()).unwrap();
    assert_eq!(
        restored.model.log_loss.to_bits(),
        report.model.log_loss.to_bits()
    );
    assert_eq!(restored.label_source, LabelSource::HyperliquidProxy);
    json["murphy"]["extra"] = true.into();
    assert!(serde_json::from_value::<Report>(json).is_err());
    let mut json = serde_json::to_value(data).unwrap();
    json["rows"][0]["extra"] = true.into();
    assert!(serde_json::from_value::<Dataset>(json).is_err());
    let mut json = serde_json::to_value(config()).unwrap();
    json["extra"] = true.into();
    assert!(serde_json::from_value::<Config>(json).is_err());
}

#[test]
fn settlement_requires_both_market_baselines_and_handles_zero_reference() {
    let mut data = dataset(&[(0.3, false)]);
    let mut config = config();
    config.label_source = LabelSource::PolymarketSettlement;
    data.label_source = config.label_source;
    let row = data.rows.first_mut().unwrap();
    row.label_source = config.label_source;
    row.market_mid = Some(0.0);
    assert_eq!(
        evaluate(&config, &data).unwrap_err(),
        ScoreError::IncompleteBaseline
    );
    data.rows.first_mut().unwrap().market_ask = Some(0.3);
    let report = evaluate(&config, &data).unwrap();
    let mid = report.baselines.market_mid.unwrap();
    near(mid.brier, 0.0);
    assert!(mid.brier_skill.is_none());
}
