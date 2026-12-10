#![allow(clippy::unwrap_used, clippy::float_arithmetic)]

use glitch_lab::{
    evidence::{EvidenceError, TrialLedger, TrialOutcome},
    study::{StudyDeclaration, StudyError},
};

const STUDY: &str = include_str!("fixtures/order-flow.toml");

#[test]
fn freezes_shared_settings_and_resolves_only_declared_cells() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let plan = study.order_flow().unwrap();
    assert_eq!(plan.market(), "BTC");
    assert_eq!(plan.horizon_ms(), 300_000);
    assert_eq!(study.cells().len(), 6);
    let restored = StudyDeclaration::from_json(study.canonical_json().as_bytes()).unwrap();
    assert_eq!(restored.sha256(), study.sha256());
    let changed = StudyDeclaration::from_toml(&STUDY.replace("1250", "1251")).unwrap();
    assert_ne!(changed.sha256(), study.sha256());
    for cell in study.cells() {
        let (_, variant) = study.order_flow_variant(cell).unwrap();
        assert_eq!(
            variant.forecast(0.5, 1.0).unwrap() > 0.5,
            cell["direction"] == "continuation"
        );
        assert_eq!(variant.haircut.to_bits(), 0.25_f64.to_bits());
    }
    let subset = StudyDeclaration::from_toml(
        &STUDY
            .replace("declared_trials = 6", "declared_trials = 3")
            .replace(", \"reversal\"", ""),
    )
    .unwrap();
    for cell in study
        .cells()
        .iter()
        .filter(|cell| cell["direction"] == "reversal")
    {
        assert!(subset.order_flow_variant(cell).is_none());
    }
}

#[test]
fn rejects_unsafe_or_undeclared_settings() {
    for (before, after) in [
        ("1250", "1249"),
        ("1250", "999"),
        (
            "measured_latency_ms = 250",
            "measured_latency_ms = 18446744073709551615",
        ),
        ("horizon_ms = 300000\ndelay", "horizon_ms = 300001\ndelay"),
        ("haircut_bps = 2500", "haircut_bps = 0"),
        ("haircut_bps = 2500", "haircut_bps = 10001"),
        ("window_ms = 10000", "window_ms = 0"),
        ("max_quote_gap_ms = 2000", "max_quote_gap_ms = 0"),
        ("max_source_age_ms = 1000", "max_source_age_ms = 0"),
        ("market = \"BTC\"", "market = \" BTC\""),
        ("bbo_ofi", "future_signal"),
        ("reversal", "unknown_direction"),
        ("feature = [", "other = ["),
        ("embargo_ms = 600000", "embargo_ms = 300000"),
        ("purged_walk_forward", "cpcv"),
        ("\"queue_probe\"", "\"wrong_control\""),
    ] {
        assert!(
            matches!(
                StudyDeclaration::from_toml(&STUDY.replace(before, after)),
                Err(StudyError::OrderFlow)
            ),
            "{before} -> {after}"
        );
    }
    assert!(StudyDeclaration::from_toml(&format!("{STUDY}\nundeclared = 1")).is_err());
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let json = study
        .canonical_json()
        .replace("\"haircut_bps\":", "\"undeclared\":");
    assert!(StudyDeclaration::from_json(json.as_bytes()).is_err());
}

#[test]
fn ledger_keeps_negative_outcomes_and_requires_every_cell() {
    let study = StudyDeclaration::from_toml(STUDY).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lab.sqlite3");
    let artifacts = glitch_store::ArtifactStore::new(dir.path());
    let mut ledger = TrialLedger::open(&db, &artifacts, &study).unwrap();
    assert!(matches!(
        ledger.export_snapshot(1),
        Err(EvidenceError::MissingCells(6))
    ));
    let outcomes = [
        TrialOutcome::Rejected,
        TrialOutcome::Failed,
        TrialOutcome::Unavailable,
        TrialOutcome::Untestable,
        TrialOutcome::Rejected,
        TrialOutcome::Failed,
    ];
    for (cell, outcome) in study.cells().iter().zip(outcomes) {
        ledger.record(cell, outcome, 2).unwrap();
    }
    ledger.export_snapshot(3).unwrap();
    drop(ledger);
    let persisted = TrialLedger::read_only(&db, &study)
        .unwrap()
        .recorded_outcomes()
        .unwrap();
    for (cell, outcome) in study.cells().iter().zip(outcomes) {
        assert_eq!(persisted.get(cell), Some(&outcome));
    }
}

fn with_replay(study: &str, digest: &str, decisions: &str) -> String {
    format!(
        "{study}\n[[order_flow.archives]]\nsummary_sha256 = \"{digest}\"\ndecision_ms = {decisions}\n"
    )
}

#[test]
fn rejects_invalid_frozen_archive_schedules() {
    let digest = "a".repeat(64);
    for decisions in ["[]", "[11249]", "[12000, 12000]", "[15000, 12000]"] {
        assert!(StudyDeclaration::from_toml(&with_replay(STUDY, &digest, decisions)).is_err());
    }
    assert!(StudyDeclaration::from_toml(&with_replay(STUDY, "bad", "[12000]")).is_err());
    let first = with_replay(STUDY, &digest, "[12500]");
    assert!(StudyDeclaration::from_toml(&with_replay(&first, &digest, "[15000]")).is_err());
    assert!(StudyDeclaration::from_toml(&with_replay(&first, &"b".repeat(64), "[12500]")).is_err());
    assert!(StudyDeclaration::from_toml(&format!("{first}unexpected = true")).is_err());
    let oversized = format!("{:?}", (12000..12033).collect::<Vec<_>>());
    assert!(StudyDeclaration::from_toml(&with_replay(STUDY, &digest, &oversized)).is_err());
    let both = with_replay(&first, &"b".repeat(64), "[12501]");
    assert_eq!(
        StudyDeclaration::from_toml(&both)
            .unwrap()
            .order_flow()
            .unwrap()
            .archive_digests()
            .collect::<Vec<_>>(),
        [digest.clone(), "b".repeat(64)]
    );
    let first = StudyDeclaration::from_toml(&first).unwrap();
    let second = StudyDeclaration::from_toml(&with_replay(STUDY, &digest, "[12501]")).unwrap();
    assert_ne!(first.sha256(), second.sha256());
}

#[test]
fn freezes_whole_bin_folds_and_purges_training_bins_at_label_overlap() {
    // The third occupied bin spans an archive boundary. The last
    // label in the second bin closes exactly at the start of the first test bin.
    let first = with_replay(STUDY, &"a".repeat(64), "[100000, 700000, 900000, 1400000]");
    let both = with_replay(&first, &"b".repeat(64), "[1500000, 2600000]");
    let study = StudyDeclaration::from_toml(&both).unwrap();
    let plan = study.order_flow_split_plan().unwrap();
    assert_eq!(plan.folds.len(), 2);
    let first = plan.folds.first().unwrap();
    let second = plan.folds.get(1).unwrap();
    assert_eq!(first.train, std::iter::once(0..1).collect::<Vec<_>>());
    assert_eq!(first.test, std::iter::once(3..5).collect::<Vec<_>>());
    assert_eq!(second.train, std::iter::once(0..5).collect::<Vec<_>>());
    assert_eq!(second.test, std::iter::once(5..6).collect::<Vec<_>>());
}

#[test]
fn missing_or_insufficient_frozen_schedule_is_untestable() {
    for input in [
        STUDY.to_owned(),
        with_replay(STUDY, &"a".repeat(64), "[100000, 110000, 120000, 130000]"),
    ] {
        let study = StudyDeclaration::from_toml(&input).unwrap();
        assert!(study.order_flow_split_plan().is_err());
    }
}

#[test]
fn keeps_fold_when_purging_removes_all_training_rows() {
    let input = with_replay(
        STUDY,
        &"a".repeat(64),
        "[599999, 1199999, 1200000, 1800000]",
    )
    .replace("initial_train_groups = 2", "initial_train_groups = 1")
    .replace(
        "max_label_horizon_ms = 300000",
        "max_label_horizon_ms = 600000",
    )
    .replace("horizon_ms = 300000", "horizon_ms = 600000");
    let study = StudyDeclaration::from_toml(&input).unwrap();
    let plan = study.order_flow_split_plan().unwrap();
    assert_eq!(plan.folds.len(), 3);
    let first = plan.folds.first().unwrap();
    let second = plan.folds.get(1).unwrap();
    assert!(first.train.is_empty());
    assert_eq!(first.test, std::iter::once(1..2).collect::<Vec<_>>());
    assert_eq!(second.train, std::iter::once(0..1).collect::<Vec<_>>());
}

#[test]
fn fold_features_fit_only_retained_past_rows_and_keep_missing_test_slots() {
    use glitch_data::tick::order_flow::OrderFlow;
    use glitch_lab::study::{OrderFlowFeatureError, OrderFlowInput};

    let input = with_replay(
        STUDY,
        &"a".repeat(64),
        "[100000, 200000, 700000, 900000, 1400000, 1500000, 2600000]",
    );
    let study = StudyDeclaration::from_toml(&input).unwrap();
    let cell = study
        .cells()
        .iter()
        .find(|cell| cell["feature"] == "integrated_ofi")
        .unwrap();
    let depth = |first: i64, second: i64| OrderFlow {
        approximate: true,
        normalized_numerators: [first, second, 0, 0, 0].map(Into::into),
        depth_denominator: 1.into(),
    };
    let low = depth(1, 0);
    let high = depth(3, 0);
    let purged = depth(0, 1000);
    let test = depth(5, 2000);
    let mut rows = [
        (100000, Some(&low)),
        (200000, Some(&high)),
        (700000, Some(&purged)),
        (900000, Some(&purged)),
        (1400000, Some(&test)),
        (1500000, None),
        (2600000, None),
    ]
    .map(|(decision_ms, fast_book)| OrderFlowInput {
        decision_ms,
        bbo: None,
        trades: None,
        fast_book,
    });

    let prepared = study.order_flow_features(cell, &rows).unwrap();
    let fold = prepared.first().unwrap();
    assert_eq!(fold.test_indices().collect::<Vec<_>>(), [4, 5]);
    let features = fold.features.as_ref().unwrap();
    let first = features.first().unwrap().as_ref().unwrap().unwrap();
    assert_eq!(first.value.to_bits(), 5.0_f64.to_bits());
    assert!(first.approximate);
    assert!(features.get(1).unwrap().as_ref().unwrap().is_none());

    rows.first_mut().unwrap().fast_book = None;
    let prepared = study.order_flow_features(cell, &rows).unwrap();
    let fold = prepared.first().unwrap();
    assert_eq!(fold.test_indices().collect::<Vec<_>>(), [4, 5]);
    assert!(matches!(
        fold.features,
        Err(glitch_stats::integrated_ofi::Error::InsufficientTraining)
    ));
    assert!(prepared.get(1).unwrap().features.is_ok());

    rows.swap(0, 1);
    assert!(matches!(
        study.order_flow_features(cell, &rows),
        Err(OrderFlowFeatureError::ScheduleMismatch)
    ));
    assert!(matches!(
        study.order_flow_features(&Default::default(), &rows),
        Err(OrderFlowFeatureError::UndeclaredCell)
    ));
}

#[test]
fn fixed_features_keep_invalid_and_missing_inputs_distinct() {
    use glitch_data::tick::order_flow::{OrderFlow, TradeFlow};
    use glitch_lab::study::{OrderFlowFeatureError, OrderFlowInput, OrderFlowRowError};

    let input = with_replay(
        STUDY,
        &"a".repeat(64),
        "[100000, 700000, 1300000, 1400000, 1900000]",
    );
    let study = StudyDeclaration::from_toml(&input).unwrap();
    let bbo = OrderFlow {
        approximate: true,
        normalized_numerators: [1.into()],
        depth_denominator: 2.into(),
    };
    let invalid = OrderFlow {
        depth_denominator: 0.into(),
        ..bbo.clone()
    };
    let signed = TradeFlow {
        buy_volume: 3.into(),
        sell_volume: 1.into(),
        unknown_side_count: 7,
    };
    let no_classified_volume = TradeFlow {
        buy_volume: 0.into(),
        sell_volume: 0.into(),
        unknown_side_count: 7,
    };
    let rows = [
        (100000, None, None),
        (700000, None, None),
        (1300000, Some(&bbo), Some(&signed)),
        (1400000, Some(&invalid), Some(&no_classified_volume)),
        (1900000, None, None),
    ]
    .map(|(decision_ms, bbo, trades)| OrderFlowInput {
        decision_ms,
        bbo,
        trades,
        fast_book: None,
    });

    for (name, approximate) in [("bbo_ofi", true), ("trade_flow", false)] {
        let cell = study
            .cells()
            .iter()
            .find(|cell| cell["feature"] == name)
            .unwrap();
        assert!(matches!(
            study.order_flow_features(cell, rows.get(..4).unwrap()),
            Err(OrderFlowFeatureError::ScheduleMismatch)
        ));
        let folds = study.order_flow_features(cell, &rows).unwrap();
        let slots = folds.first().unwrap().features.as_ref().unwrap();
        let value = slots.first().unwrap().as_ref().unwrap().unwrap();
        assert_eq!(value.value.to_bits(), 0.5_f64.to_bits());
        assert_eq!(value.approximate, approximate);
        let second = slots.get(1).unwrap();
        if approximate {
            assert!(matches!(second, Err(OrderFlowRowError::Flow(_))));
        } else {
            assert!(matches!(second, Ok(None)));
        }
        let last = folds.get(1).unwrap().features.as_ref().unwrap();
        assert!(matches!(last.as_slice(), [Ok(None)]));
    }
}

#[test]
fn forecast_rows_pair_on_the_frozen_schedule_and_keep_unavailable_decisions() -> Result<(), String>
{
    use glitch_data::tick::order_flow::OrderFlow;
    use glitch_lab::study::{
        OrderFlowForecastError, OrderFlowForecastInput, OrderFlowForecastSlot, OrderFlowInput,
        OrderFlowQueueProbe, OrderFlowTarget,
    };
    use glitch_stats::scoring::LabelSource;

    let decisions = [100000, 700000, 1300000, 1400000, 1500000, 1900000];
    let study = StudyDeclaration::from_toml(&with_replay(
        STUDY,
        &"a".repeat(64),
        &format!("{decisions:?}"),
    ))
    .unwrap();
    let cell = study
        .cells()
        .iter()
        .find(|cell| cell["feature"] == "bbo_ofi" && cell["direction"] == "continuation")
        .unwrap();
    let book = OrderFlow {
        approximate: true,
        normalized_numerators: [1.into()],
        depth_denominator: 2.into(),
    };
    let mut inputs = decisions.map(|decision_ms| OrderFlowForecastInput {
        flow: OrderFlowInput {
            decision_ms,
            bbo: Some(&book),
            trades: None,
            fast_book: None,
        },
        queue_probe: Some(OrderFlowQueueProbe {
            received_ms: decision_ms - 1250,
            call: None,
        }),
        target: Some(OrderFlowTarget {
            decision_ms,
            event_id: decision_ms.to_string(),
            slot_start_ms: decision_ms,
            slot_end_ms: decision_ms + 300000,
            baseline_at_ms: decision_ms,
            executable_baseline: 0.6,
            outcome: true,
        }),
    });
    let [
        _train_a,
        _train_b,
        paired,
        missing_queue,
        missing_target,
        missing_feature,
    ] = &mut inputs;
    paired.queue_probe.as_mut().unwrap().call = Some(false);
    missing_queue.queue_probe = None;
    missing_target.target = None;
    missing_feature.flow.bbo = None;

    let folds = study
        .order_flow_forecasts(cell, LabelSource::HyperliquidProxy, &inputs)
        .unwrap();
    let first = folds.first().unwrap().rows.as_ref().unwrap();
    let [
        OrderFlowForecastSlot::Paired(row),
        OrderFlowForecastSlot::MissingQueue,
        OrderFlowForecastSlot::MissingTarget,
    ] = first.as_slice()
    else {
        return Err(format!("unexpected held-out census: {first:?}"));
    };
    assert_eq!(row.forecast.label_source, LabelSource::HyperliquidProxy);
    assert_eq!(row.forecast.decision_at_ms, 1300000);
    assert_eq!(row.forecast.baseline_at_ms, 1300000);
    assert_eq!(
        row.forecast.executable_baseline.to_bits(),
        0.6_f64.to_bits()
    );
    assert_eq!(
        row.forecast.model.to_bits(),
        study
            .order_flow_variant(cell)
            .unwrap()
            .1
            .forecast(0.6, 0.5)
            .unwrap()
            .to_bits()
    );
    assert_eq!(row.queue_call, Some(false));
    assert!(row.approximate);
    assert!(matches!(
        folds.last().unwrap().rows.as_ref().unwrap().as_slice(),
        [OrderFlowForecastSlot::MissingFeature]
    ));

    let [_, _, paired, ..] = &mut inputs;
    paired.queue_probe.as_mut().unwrap().call = None;
    let valid_target = paired.target.clone().unwrap();
    let mut unknown_field = serde_json::to_value(&valid_target).unwrap();
    unknown_field
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), true.into());
    assert!(serde_json::from_value::<OrderFlowTarget>(unknown_field).is_err());
    for target in [
        OrderFlowTarget {
            decision_ms: 1400000,
            ..valid_target.clone()
        },
        OrderFlowTarget {
            baseline_at_ms: 1300001,
            ..valid_target.clone()
        },
        OrderFlowTarget {
            slot_end_ms: 1600001,
            ..valid_target.clone()
        },
        OrderFlowTarget {
            slot_end_ms: 1300000,
            ..valid_target.clone()
        },
        OrderFlowTarget {
            executable_baseline: "NaN".parse().unwrap(),
            ..valid_target.clone()
        },
    ] {
        let [_, _, paired, ..] = &mut inputs;
        paired.target = Some(target);
        assert!(matches!(
            study.order_flow_forecasts(cell, LabelSource::HyperliquidProxy, &inputs),
            Err(OrderFlowForecastError::InvalidTarget { index: 2 })
        ));
    }
    let [_, _, paired, ..] = &mut inputs;
    paired.target = Some(valid_target);
    paired.queue_probe.as_mut().unwrap().received_ms += 1;
    assert!(matches!(
        study.order_flow_forecasts(cell, LabelSource::HyperliquidProxy, &inputs),
        Err(OrderFlowForecastError::InvalidQueue { index: 2 })
    ));
    let [_, _, paired, ..] = &mut inputs;
    paired.queue_probe.as_mut().unwrap().received_ms -= 2002;
    assert!(matches!(
        study.order_flow_forecasts(cell, LabelSource::HyperliquidProxy, &inputs),
        Err(OrderFlowForecastError::InvalidQueue { index: 2 })
    ));
    let [_, _, paired, ..] = &mut inputs;
    paired.queue_probe.as_mut().unwrap().received_ms += 2001;
    let folds = study
        .order_flow_forecasts(cell, LabelSource::HyperliquidProxy, &inputs)
        .unwrap();
    assert!(matches!(
        folds.first().unwrap().rows.as_ref().unwrap().first().unwrap(),
        OrderFlowForecastSlot::Paired(row) if row.queue_call.is_none()
    ));
    Ok(())
}
