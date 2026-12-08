#![allow(
    clippy::disallowed_types,
    clippy::float_arithmetic,
    clippy::unwrap_used,
    clippy::indexing_slicing
)]

use glitch_stats::{
    predictive_gate::{GateError, Plan, PrimaryLoss, Row, evaluate},
    scoring::LabelSource,
};
use rand_chacha::{
    ChaCha20Rng,
    rand_core::{RngCore, SeedableRng},
};

const DAY: u64 = 86_400_000;

fn plan(days: u64) -> Plan {
    Plan {
        trial_id: "fixture-1".into(),
        primary_loss: PrimaryLoss::Brier,
        label_source: LabelSource::HyperliquidProxy,
        fit_ended_at_ms: DAY - 1,
        evaluation_start_ms: DAY,
        evaluation_end_ms: (days + 1) * DAY,
        hac_lags: 1,
        bootstrap_block_days: 2,
        bootstrap_draws: 512,
        seed: 782,
    }
}

fn fixture(days: u64, slots: u64, mut outcome: impl FnMut() -> bool) -> Vec<Row> {
    (1..=days)
        .flat_map(|day| (0..slots).map(move |slot| day * DAY + slot * 1_000))
        .map(|start| Row {
            event_id: start.to_string(),
            label_source: LabelSource::HyperliquidProxy,
            decision_at_ms: start,
            baseline_at_ms: start,
            slot_start_ms: start,
            slot_end_ms: start + 1_000,
            model: 0.01,
            executable_baseline: 0.03,
            outcome: outcome(),
        })
        .collect()
}

#[test]
fn rejects_misalignment_leakage_and_unknown_fields() {
    let declaration = plan(32);
    let mut rows = fixture(32, 1, || false);
    rows[0].baseline_at_ms += 1;
    assert_eq!(
        evaluate(&declaration, &rows).unwrap_err(),
        GateError::TimestampMismatch
    );
    rows[0].baseline_at_ms -= 1;
    let mut leaked = declaration.clone();
    leaked.fit_ended_at_ms = DAY;
    assert_eq!(
        evaluate(&leaked, &rows).unwrap_err(),
        GateError::InvalidPlan
    );
    rows[0].label_source = LabelSource::PolymarketSettlement;
    assert_eq!(
        evaluate(&declaration, &rows).unwrap_err(),
        GateError::LabelSource
    );
    rows[0].label_source = LabelSource::HyperliquidProxy;
    rows[0].model = f64::NAN;
    assert_eq!(
        evaluate(&declaration, &rows).unwrap_err(),
        GateError::Probability
    );
    let mut json = serde_json::to_value(&declaration).unwrap();
    json["optional_stopping"] = true.into();
    assert!(serde_json::from_value::<Plan>(json).is_err());
}

#[test]
fn paired_loss_and_overlap_accounting() {
    let mut index = 0;
    let rows = fixture(32, 1, || {
        index += 1;
        index == 1
    });
    let declaration = plan(32);
    let original = evaluate(&declaration, &rows).unwrap();
    let expected = 0.04 / 32.0 - 0.0008;
    assert!((original.mean_difference - expected).abs() < 1e-14);

    let duplicated: Vec<_> = rows
        .iter()
        .flat_map(|row| {
            let mut nested = row.clone();
            nested.event_id.push_str("-nested");
            nested.slot_end_ms -= 1;
            [row.clone(), nested]
        })
        .collect();
    let report = evaluate(&declaration, &duplicated).unwrap();
    assert_eq!(report.rows, 64);
    assert_eq!(report.event_clusters, 64);
    assert_eq!(report.overlap_clusters, 32);
    assert_eq!(report.utc_day_clusters, 32);
    assert_eq!(report.effective_sample_size, 32.0);
    assert!((report.mean_difference - original.mean_difference).abs() < 1e-14);
    assert!((report.hac_upper - original.hac_upper).abs() < 1e-14);
    assert_eq!(report.plan.trial_id, declaration.trial_id);
    assert!(!report.passed);
    let mut json = serde_json::to_value(&report).unwrap();
    json["unexpected"] = true.into();
    assert!(serde_json::from_value::<glitch_stats::predictive_gate::Report>(json).is_err());
}

#[test]
fn seeded_null_and_two_point_edge() {
    // At 2%, model and baseline are equidistant from the true probability.
    // At 1%, the model is truthful and the baseline has a 2 percentage point error.
    let mut rng = ChaCha20Rng::seed_from_u64(67);
    let declaration = plan(128);
    for (truth, accepted) in [(0.02, 4..=18), (0.01, 144..=160)] {
        let mut passes = 0;
        for _ in 0..160 {
            let rows = fixture(128, 16, || {
                f64::from(rng.next_u32()) / 4_294_967_296.0 < truth
            });
            let rows: Vec<_> = rows
                .into_iter()
                .flat_map(|row| {
                    let mut nested = row.clone();
                    nested.event_id.push_str("-nested");
                    nested.slot_end_ms -= 1;
                    [row, nested]
                })
                .collect();
            passes += u32::from(evaluate(&declaration, &rows).unwrap().passed);
        }
        eprintln!("truth={truth}, passes={passes}/160");
        assert!(accepted.contains(&passes));
    }
}

#[test]
fn rejects_duplicate_decisions_missing_days_and_constant_advantage() {
    let declaration = plan(32);
    let mut rows = fixture(32, 3, || false);
    let constant = evaluate(&declaration, &rows).unwrap();
    assert!(!constant.passed);
    assert!(constant.dm_statistic.is_none());
    rows.push(rows[0].clone());
    assert_eq!(
        evaluate(&declaration, &rows).unwrap_err(),
        GateError::InvalidEvent
    );
    rows.pop();
    rows.drain(..3);
    assert_eq!(
        evaluate(&declaration, &rows).unwrap_err(),
        GateError::MissingDay
    );
}

#[test]
fn log_loss_reuses_scoring_boundary_clipping() {
    let mut declaration = plan(32);
    declaration.primary_loss = PrimaryLoss::LogLoss;
    let mut rows = fixture(32, 1, || true);
    for row in &mut rows {
        row.model = 1.0;
        row.executable_baseline = 0.0;
    }
    let report = evaluate(&declaration, &rows).unwrap();
    let expected = 1e-6_f64.ln() - (1.0_f64 - 1e-6).ln();
    assert!((report.mean_difference - expected).abs() < 1e-12);
}
