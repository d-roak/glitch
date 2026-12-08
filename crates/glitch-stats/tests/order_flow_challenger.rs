#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use glitch_data::tick::order_flow::{OrderFlow, TradeFlow};
use glitch_stats::order_flow_challenger::{
    ComparisonError, Direction, Error, Feature, Variant, compare,
};
use glitch_stats::predictive_gate::{Plan, PrimaryLoss, Row};
use glitch_stats::scoring::LabelSource;

#[test]
fn fixed_logit_shift_preserves_prior_and_reverses_direction() {
    let mut variant = Variant {
        direction: Direction::Continuation,
        haircut: 0.5,
    };
    assert_eq!(variant.forecast(0.25, 0.0).unwrap(), 0.25);
    // A +ln(3) shift takes prior odds 1:3 to 1:1.
    let signal = 2.0 * 3.0_f64.ln();
    assert!((variant.forecast(0.25, signal).unwrap() - 0.5).abs() < 1e-14);
    variant.direction = Direction::Reversal;
    assert!((variant.forecast(0.25, signal).unwrap() - 0.1).abs() < 1e-14);
    assert_eq!(variant.forecast(1.0, signal), Err(Error::Probability));
    assert_eq!(variant.forecast(0.25, f64::NAN), Err(Error::NumericRange));
    variant.haircut = 1.01;
    assert_eq!(variant.forecast(0.25, signal), Err(Error::Haircut));
}

#[test]
fn exact_terms_at_feature_boundary_and_missing_volume() {
    let mut book = OrderFlow {
        approximate: true,
        normalized_numerators: [3.into()],
        depth_denominator: 2.into(),
    };
    let feature = Feature::from_bbo(&book).unwrap();
    assert_eq!(feature.value, 1.5);
    assert!(feature.approximate);
    book.normalized_numerators = [9_007_199_254_740_993_i64.into()];
    assert_eq!(Feature::from_bbo(&book), Err(Error::NumericRange));
    book.depth_denominator = 0.into();
    assert_eq!(Feature::from_bbo(&book), Err(Error::InvalidFlow));

    let trades = TradeFlow {
        buy_volume: 3.into(),
        sell_volume: 1.into(),
        unknown_side_count: 7,
    };
    assert_eq!(Feature::from_trades(&trades).unwrap().unwrap().value, 0.5);
    assert_eq!(Feature::from_trades(&TradeFlow::default()).unwrap(), None);
}

#[test]
fn matched_controls_use_same_outcomes_and_keep_executable_gate() {
    const DAY: u64 = 86_400_000;
    let plan = Plan {
        trial_id: "synthetic-order-flow".into(),
        primary_loss: PrimaryLoss::Brier,
        label_source: LabelSource::Synthetic,
        fit_ended_at_ms: DAY - 1,
        evaluation_start_ms: DAY,
        evaluation_end_ms: 33 * DAY,
        hac_lags: 1,
        bootstrap_block_days: 2,
        bootstrap_draws: 500,
        seed: 79,
    };
    let variant = Variant {
        direction: Direction::Continuation,
        haircut: 1.0,
    };
    let model = variant.forecast(0.5, 3.0_f64.ln()).unwrap();
    let rows = (1..=32)
        .map(|day| Row {
            event_id: format!("event-{day}"),
            label_source: LabelSource::Synthetic,
            decision_at_ms: day * DAY,
            baseline_at_ms: day * DAY,
            slot_start_ms: day * DAY,
            slot_end_ms: day * DAY + 1000,
            model,
            executable_baseline: 0.625,
            outcome: day != 32,
        })
        .collect::<Vec<_>>();
    let mut calls = vec![None; 32];
    calls[0] = Some(true);
    calls[31] = Some(false);
    let report = compare(&plan, &rows, &calls).unwrap();
    assert_eq!(report.executable.rows, 32);
    assert_eq!(report.no_signal.mean_difference, -0.171875);
    assert_eq!(report.queue_probe.mean_difference, -0.15625);
    assert_ne!(
        report.executable.mean_difference,
        report.no_signal.mean_difference
    );
    assert!(report.queue_probe.hac_upper.is_finite());
    assert!(report.queue_probe.bootstrap_upper.is_finite());
    assert_eq!(
        compare(&plan, &rows, &calls[..31]).unwrap_err(),
        ComparisonError::UnmatchedControl
    );
    let mut json = serde_json::to_value(report).unwrap();
    json["unexpected"] = true.into();
    assert!(
        serde_json::from_value::<glitch_stats::order_flow_challenger::Comparison>(json).is_err()
    );
}
