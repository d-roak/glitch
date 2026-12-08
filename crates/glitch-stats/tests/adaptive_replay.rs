#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use glitch_stats::adaptive_replay::{Error, Learner, Observation, Released, replay};
use proptest::prelude::*;

#[derive(Default)]
struct Counts {
    positive: u32,
    total: u32,
}

impl Learner<u32, bool> for Counts {
    type Prediction = (u32, u32, u32);
    type Error = std::convert::Infallible;

    fn predict(&self, feature: &u32) -> Result<Self::Prediction, Self::Error> {
        Ok((*feature, self.positive, self.total))
    }

    fn update(&mut self, _: &u32, outcome: &bool) -> Result<(), Self::Error> {
        self.total += 1;
        self.positive += u32::from(*outcome);
        Ok(())
    }
}

fn row(decision_ms: i64, release: Option<(i64, bool)>, feature: u32) -> Observation<u32, bool> {
    Observation {
        decision_ms,
        feature,
        released: release.map(|(at_ms, outcome)| Released { at_ms, outcome }),
    }
}

#[test]
fn overlapping_and_unresolved_rows_use_only_strictly_earlier_releases() {
    let rows = [
        row(1, Some((5, true)), 10),
        row(2, Some((3, false)), 20),
        row(3, None, 30),
        row(4, Some((5, true)), 40),
        row(5, None, 50),
        row(5, None, 51),
        row(6, None, 60),
    ];
    assert_eq!(
        replay(Counts::default(), &rows).unwrap(),
        [
            (10, 0, 0),
            (20, 0, 0),
            (30, 0, 0),
            (40, 0, 1),
            (50, 0, 1),
            (51, 0, 1),
            (60, 2, 3)
        ]
    );
}

#[test]
fn rejects_bad_chronology() {
    for rows in [
        vec![row(2, None, 0), row(1, None, 0)],
        vec![row(1, None, 0), row(2, Some((2, true)), 0)],
        vec![row(2, Some((1, true)), 0)],
        vec![row(-1, None, 0)],
    ] {
        assert!(matches!(
            replay(Counts::default(), &rows),
            Err(Error::Chronology { .. })
        ));
    }
}

proptest! {
    #[test]
    fn decision_prefix_survives_future_features_and_unreleased_outcomes(
        cases in prop::collection::vec((any::<u32>(), 1_i64..12, any::<bool>()), 1..30),
    ) {
        let original: Vec<_> = cases.iter().zip(0_i64..).map(|(&(feature, delay, outcome), at)| {
            row(at, Some((at + delay, outcome)), feature)
        }).collect();

        let baseline = replay(Counts::default(), &original).unwrap();
        for end in 1..=original.len() {
            let at = original[end - 1].decision_ms;
            let changed: Vec<_> = original.iter().cloned().map(|mut row| {
                if row.decision_ms > at {
                    row.feature = !row.feature;
                }
                if let Some(released) = &mut row.released
                    && released.at_ms >= at
                {
                    released.outcome = !released.outcome;
                    released.at_ms += 10;
                }
                row
            }).collect();

            let perturbed = replay(Counts::default(), &changed).unwrap();
            let truncated = replay(Counts::default(), &original[..end]).unwrap();
            prop_assert_eq!(&baseline[..end], &perturbed[..end]);
            prop_assert_eq!(&baseline[..end], &truncated);
        }
    }
}
