#![allow(clippy::unwrap_used, clippy::single_range_in_vec_init)]

use super::*;
use glitch_stats::validation::Config;

#[test]
fn legacy_boundaries_match_the_archived_index_formulas() {
    for count in 0..=503 {
        let window = |bars_per_hour| SplitWindow {
            rows: count,
            bars_per_hour,
        };
        let plan = NamedSplitter::Chronological311V1
            .folds(window(None), None)
            .unwrap();
        assert_eq!(
            plan.folds,
            vec![Fold {
                train: vec![0..count * 3 / 5],
                validate: vec![count * 3 / 5..count * 4 / 5],
                test: vec![count * 4 / 5..count],
            }]
        );
        for bars_per_hour in [1, 4, 12, 60] {
            for (splitter, unit) in [
                (NamedSplitter::BlocksIndexV1, 1),
                (NamedSplitter::BlocksHourAlignedV1, bars_per_hour),
            ] {
                let plan = splitter.folds(window(Some(bars_per_hour)), None).unwrap();
                assert_eq!(plan.folds.len(), 5);
                for (i, fold) in plan.folds.iter().enumerate() {
                    let bound = |i| (count / unit) * i / 5 * unit;
                    assert_eq!(fold.test, vec![bound(i)..bound(i + 1)]);
                    assert!(fold.train.is_empty() && fold.validate.is_empty());
                }
            }
        }
    }
}

#[test]
fn purged_adapters_preserve_the_shared_validation_plan() {
    let labels: Vec<_> = (0..24)
        .map(|i| Interval {
            start_ms: i * 10,
            end_ms: i * 10 + 3,
        })
        .collect();
    let config = Config {
        groups: 6,
        test_groups: 2,
        initial_train_groups: 1,
        embargo_ms: 10,
        max_label_horizon_ms: 3,
    };
    let expected = validation::plan(config, &labels).unwrap();
    let window = SplitWindow {
        rows: labels.len(),
        bars_per_hour: None,
    };
    for (splitter, splits, paths) in [
        (
            NamedSplitter::PurgedWalkForward(config),
            expected.walk_forward,
            None,
        ),
        (
            NamedSplitter::Cpcv(config),
            expected.cpcv,
            Some(expected.paths.len()),
        ),
    ] {
        let plan = splitter.folds(window, Some(&labels)).unwrap();
        assert_eq!(plan.folds.len(), splits.len());
        assert_eq!(plan.cpcv_path_count, paths);
        assert_eq!(
            plan.warning,
            paths.map(|_| "CPCV paths are not independent")
        );
        for (fold, split) in plan.folds.iter().zip(splits) {
            assert_eq!(
                fold.train.iter().cloned().flatten().collect::<Vec<_>>(),
                split.train
            );
            assert_eq!(
                fold.test,
                split
                    .test
                    .into_iter()
                    .map(|block| block.rows)
                    .collect::<Vec<_>>()
            );
            assert!(fold.validate.is_empty());
        }
    }
}

#[test]
fn unsupported_plans_fail_without_falling_back() {
    let window = SplitWindow {
        rows: 24,
        bars_per_hour: None,
    };
    let config = Config {
        groups: 6,
        test_groups: 2,
        initial_train_groups: 1,
        embargo_ms: 10,
        max_label_horizon_ms: 3,
    };
    assert!(matches!(
        NamedSplitter::Cpcv(config).folds(window, None),
        Err(SplitError::MissingLabels)
    ));
    assert!(matches!(
        NamedSplitter::BlocksHourAlignedV1.folds(window, None),
        Err(SplitError::MissingHourlyGrid)
    ));
    assert!(matches!(
        NamedSplitter::resolve("unknown", None),
        Err(SplitError::UnavailableSplitter(_))
    ));
    assert!(matches!(
        NamedSplitter::resolve("cpcv", None),
        Err(SplitError::UnavailableSplitter(_))
    ));
}
