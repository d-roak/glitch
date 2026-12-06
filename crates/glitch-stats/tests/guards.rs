#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_stats::{
    permutation::{BlockMode, Matching, PermutationPlan, blocked_permutation},
    stability::{Axis, GridPoint, GridScore, StabilityPlan, parameter_stability},
};

fn plan(mode: BlockMode, blocks: usize) -> PermutationPlan {
    PermutationPlan {
        trial_id: "feature-1".into(),
        score_unit: "integer score gain".into(),
        seed: 73,
        draws: 1_000,
        alpha_ppm: 50_000,
        first_bar_ms: 0,
        bar_ms: if mode == BlockMode::WithinUtcDay {
            10_800_000
        } else {
            1
        },
        rows_per_block: 4,
        label_horizon_ms: 4,
        mode,
        matching: Matching::Intensity {
            bins: vec![0; blocks],
        },
    }
}

#[test]
fn shuffles_whole_blocks_within_day_and_intensity_bin() {
    let mut plan = plan(BlockMode::WithinUtcDay, 8);
    plan.matching = Matching::Intensity {
        bins: vec![0, 0, 1, 2, 1, 1, 0, 2],
    };
    let mut changed = false;
    let report = blocked_permutation(&plan, 32, |order| {
        for (destination, source) in order.as_chunks::<4>().0.iter().enumerate() {
            let first = *source.first().unwrap();
            assert_eq!(first % 4, 0);
            assert!(source.iter().copied().eq(first..first + 4));
            assert_eq!(destination / 2, first / 8);
            let Matching::Intensity { bins } = &plan.matching else {
                unreachable!()
            };
            assert_eq!(bins.get(destination), bins.get(first / 4));
            changed |= destination != first / 4;
        }
        let mut sorted = order.to_vec();
        sorted.sort_unstable();
        assert!(sorted.into_iter().eq(0..32));
        Some(0)
    })
    .unwrap();
    assert!(changed);
    assert_eq!(report.p_numerator, 1_001);
    assert_eq!(report.p_denominator, 1_001);
    assert_eq!(report.plan, plan);
    assert!(!report.reject_null);
}

#[test]
fn rejects_short_blocks_partial_panels_and_degenerate_strata() {
    let mut plan = plan(BlockMode::Continuous, 2);
    assert!(blocked_permutation(&plan, 7, |_| Some(1)).is_err());
    plan.label_horizon_ms = 5;
    assert!(blocked_permutation(&plan, 8, |_| Some(1)).is_err());
    plan.label_horizon_ms = 4;
    plan.matching = Matching::Intensity { bins: vec![0, 1] };
    assert!(blocked_permutation(&plan, 8, |_| Some(1)).is_err());
    plan.matching = Matching::Unrestricted {};
    plan.draws = 999;
    assert!(blocked_permutation(&plan, 8, |_| Some(1)).is_err());
    plan.draws = 1_000;
    assert!(blocked_permutation(&plan, 8, |_| None).is_err());
    plan.mode = BlockMode::WholeUtcDays;
    assert!(blocked_permutation(&plan, 8, |_| Some(1)).is_err());
    plan.bar_ms = 21_600_000;
    assert!(blocked_permutation(&plan, 8, |_| Some(1)).is_ok());
    plan.first_bar_ms = 1;
    assert!(blocked_permutation(&plan, 8, |_| Some(1)).is_err());
}

fn grid() -> (StabilityPlan, Vec<GridScore>) {
    (
        StabilityPlan {
            score_unit: "micro score".into(),
            axes: vec![Axis {
                name: "window_bars".into(),
                values: vec![5, 10, 20],
            }],
            points: [5, 10, 20]
                .into_iter()
                .map(|value| GridPoint {
                    trial_id: format!("window-{value}"),
                    values: vec![value],
                })
                .collect(),
            chosen_trial_id: "window-10".into(),
            tolerance: 4,
            catastrophic_below: -10,
        },
        vec![
            GridScore::Measured { score: 96 },
            GridScore::Measured { score: 100 },
            GridScore::Measured { score: 103 },
        ],
    )
}

#[test]
fn flat_grid_passes_and_cliffs_or_failed_neighbours_veto() {
    let (plan, flat) = grid();
    let report = parameter_stability(&plan, &flat).unwrap();
    assert!(report.passed);
    assert_eq!(report.scores, flat);
    let mut cliff = flat.clone();
    *cliff.first_mut().unwrap() = GridScore::Measured { score: -11 };
    assert!(!parameter_stability(&plan, &cliff).unwrap().passed);
    *cliff.first_mut().unwrap() = GridScore::Failed {};
    assert!(!parameter_stability(&plan, &cliff).unwrap().passed);
    assert!(parameter_stability(&plan, &cliff[..2]).is_err());
    let mut incomplete = plan;
    incomplete.points.pop();
    assert!(parameter_stability(&incomplete, &cliff[..2]).is_err());
}

#[test]
fn serially_dependent_null_calibrates_and_planted_signal_rejects() {
    const BLOCKS: usize = 12;
    let mut plan = plan(BlockMode::Continuous, BLOCKS);
    plan.matching = Matching::Unrestricted {};
    let mut state = 0xc246_9132_fb54_4853_u64;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        i64::try_from(state >> 48).unwrap()
    };
    let mut rejections = 0;
    for _ in 0..400 {
        // Independent, exchangeable blocks with a shared shock across four consecutive bars.
        let labels: Vec<_> = (0..BLOCKS)
            .flat_map(|_| {
                let shock = next() * 10;
                [
                    shock + next(),
                    shock + next(),
                    shock + next(),
                    shock + next(),
                ]
            })
            .collect();
        let signal: Vec<_> = (0..BLOCKS * 4).map(|_| next()).collect();
        let score = |order: &[usize], signal: &[i64]| {
            Some(
                order
                    .iter()
                    .zip(signal)
                    .map(|(&source, &x)| labels.get(source).unwrap() * x)
                    .sum(),
            )
        };
        let report =
            blocked_permutation(&plan, labels.len(), |order| score(order, &signal)).unwrap();
        rejections += usize::from(report.reject_null);
        let planted =
            blocked_permutation(&plan, labels.len(), |order| score(order, &labels)).unwrap();
        assert!(planted.reject_null);
    }
    // A prespecified binomial sampling band around 20 expected rejections.
    eprintln!("synthetic null: {rejections}/400 rejections at nominal 5%");
    assert!((10..=30).contains(&rejections), "{rejections}/400");
}

#[test]
fn rejects_unknown_fields_and_round_trips_reports() {
    let plan = plan(BlockMode::Continuous, 2);
    let report = blocked_permutation(&plan, 8, |_| Some(1)).unwrap();
    let mut json = serde_json::to_value(&report).unwrap();
    assert_eq!(
        serde_json::from_value::<glitch_stats::permutation::PermutationReport>(json.clone())
            .unwrap(),
        report
    );
    json["plan"]["matching"]["unknown"] = true.into();
    assert!(serde_json::from_value::<glitch_stats::permutation::PermutationReport>(json).is_err());
    assert!(serde_json::from_str::<Matching>(r#"{"kind":"unrestricted","extra":0}"#).is_err());
    assert!(serde_json::from_str::<GridScore>(r#"{"status":"failed","extra":0}"#).is_err());
    let (plan, scores) = grid();
    let report = parameter_stability(&plan, &scores).unwrap();
    let mut json = serde_json::to_value(&report).unwrap();
    assert_eq!(
        serde_json::from_value::<glitch_stats::stability::StabilityReport>(json.clone()).unwrap(),
        report
    );
    json["plan"]["points"][0]["unexpected"] = 1.into();
    assert!(serde_json::from_value::<glitch_stats::stability::StabilityReport>(json).is_err());
}

#[test]
fn only_axis_adjacent_points_can_veto_an_edge_choice() {
    let (mut plan, _) = grid();
    plan.axes.push(Axis {
        name: "threshold".into(),
        values: vec![1, 3],
    });
    plan.points = [5, 10, 20]
        .into_iter()
        .flat_map(|window| {
            [1, 3].into_iter().map(move |threshold| GridPoint {
                trial_id: format!("{window}-{threshold}"),
                values: vec![window, threshold],
            })
        })
        .collect();
    plan.chosen_trial_id = "5-1".into();
    let good = GridScore::Measured { score: 100 };
    let report = parameter_stability(
        &plan,
        &[good, good, good, GridScore::Unavailable {}, good, good],
    )
    .unwrap();
    assert!(report.passed);
    assert_eq!(report.neighbour_trial_ids, ["10-1", "5-3"]);
}

#[test]
fn seeded_draws_replay_and_missing_null_scores_fail_closed() {
    use glitch_stats::permutation::PermutationError;

    let plan = plan(BlockMode::Continuous, 2);
    let score = |order: &[usize]| Some(i64::try_from(*order.first().unwrap()).unwrap());
    let first = blocked_permutation(&plan, 8, score).unwrap();
    let replay = blocked_permutation(&plan, 8, score).unwrap();
    assert_eq!(first, replay);
    assert!(first.null_gains.contains(&4));
    let mut calls = 0;
    assert_eq!(
        blocked_permutation(&plan, 8, |_| {
            calls += 1;
            (calls == 1).then_some(0)
        }),
        Err(PermutationError::MissingNullGain(1))
    );
}
