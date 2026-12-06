#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_stats::validation::{Config, Error, Interval, plan};
use std::collections::BTreeSet;

fn config() -> Config {
    Config {
        groups: 6,
        test_groups: 2,
        initial_train_groups: 1,
        embargo_ms: 10,
        max_label_horizon_ms: 10,
    }
}

fn intervals(times: &[(u64, u64)]) -> Vec<Interval> {
    times
        .iter()
        .map(|&(start_ms, end_ms)| Interval { start_ms, end_ms })
        .collect()
}

#[test]
fn purge_matches_closed_intersection_and_embargo_excludes_exact_starts() {
    // Includes touching, nested, and disjoint intervals and uneven time gaps.
    let labels = intervals(&[
        (0, 10),
        (4, 6),
        (10, 12),
        (15, 20),
        (22, 23),
        (30, 30),
        (31, 31),
        (33, 35),
        (40, 42),
        (45, 50),
        (50, 50),
        (60, 61),
    ]);
    let result = plan(config(), &labels).unwrap();
    for split in result.cpcv.iter().chain(&result.walk_forward) {
        let expected: Vec<_> = (0..labels.len())
            .filter(|&row| {
                let candidate = labels[row];
                !split.test.iter().any(|block| {
                    let end = block.rows.clone().map(|i| labels[i].end_ms).max().unwrap();
                    (end < candidate.start_ms && candidate.start_ms <= end + 10)
                        || block.rows.clone().any(|i| {
                            labels[i].start_ms <= candidate.end_ms
                                && candidate.start_ms <= labels[i].end_ms
                        })
                })
            })
            .collect();
        let limit = split.test.first().unwrap().rows.start;
        if split.test.len() == 1 {
            assert_eq!(
                split.train,
                expected
                    .into_iter()
                    .filter(|row| *row < limit)
                    .collect::<Vec<_>>()
            );
        } else {
            assert_eq!(split.train, expected);
        }
    }
}

#[test]
fn each_held_out_block_appears_exactly_once_across_complete_paths() {
    let labels = intervals(&(0..13).map(|i| (i * 30, i * 30)).collect::<Vec<_>>());
    let result = plan(config(), &labels).unwrap();
    assert_eq!(result.cpcv.len(), 15);
    assert_eq!(result.walk_forward.len(), 5);
    assert_eq!(result.paths.len(), 5);
    assert_eq!(
        result.cpcv.last().unwrap().test.last().unwrap().rows,
        10..13
    );
    let mut uses = BTreeSet::new();
    for path in &result.paths {
        assert_eq!(path.len(), 6);
        for (group, &split) in path.iter().enumerate() {
            assert!(
                result.cpcv[split]
                    .test
                    .iter()
                    .any(|block| block.group == group)
            );
            assert!(uses.insert((split, group)));
        }
    }
    assert_eq!(uses.len(), 30);
}

#[test]
fn rejects_invalid_inputs_and_keeps_empty_training_splits_visible() {
    let valid = intervals(&[(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 5)]);
    assert_eq!(
        plan(
            Config {
                test_groups: 6,
                ..config()
            },
            &valid
        ),
        Err(Error::Config)
    );
    assert_eq!(
        plan(
            Config {
                embargo_ms: 9,
                ..config()
            },
            &valid
        ),
        Err(Error::Config)
    );
    assert_eq!(plan(config(), &valid[..5]), Err(Error::TooFewLabels));
    let mut malformed = valid.clone();
    malformed[1].end_ms = 0;
    assert_eq!(plan(config(), &malformed), Err(Error::InvalidLabel(1)));
    malformed[1].end_ms = 12;
    assert_eq!(plan(config(), &malformed), Err(Error::InvalidLabel(1)));
    malformed.swap(0, 1);
    malformed[0].end_ms = 1;
    assert_eq!(plan(config(), &malformed), Err(Error::InvalidLabel(1)));
    let labels = intervals(&[(0, 5); 6]);
    assert!(
        plan(config(), &labels)
            .unwrap()
            .cpcv
            .iter()
            .all(|split| split.train.is_empty())
    );
    let labels = intervals(&[(u64::MAX, u64::MAX); 6]);
    assert_eq!(plan(config(), &labels), Err(Error::EmbargoOverflow));
}
