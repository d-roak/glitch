mod support;

use proptest::prelude::*;
use support::{PrefixViolation, check_prefix};

fn trailing_sum(inputs: &[i16]) -> Vec<i32> {
    let mut previous = 0;
    inputs
        .iter()
        .map(|&current| {
            let sum = i32::from(previous) + i32::from(current);
            previous = current;
            sum
        })
        .collect()
}

// The five-point, degree-two Savitzky–Golay center coefficients,
// scaled by 35 to keep the negative control in integer arithmetic.
fn centered_quadratic(inputs: &[i16]) -> Vec<Option<i32>> {
    let centers = inputs.windows(5).map(|window| {
        Some(
            window
                .iter()
                .zip([-3, 12, 17, 12, -3])
                .map(|(&value, weight)| i32::from(value) * weight)
                .sum(),
        )
    });
    let mut output = vec![None; inputs.len()];
    for (slot, center) in output.iter_mut().skip(2).zip(centers) {
        *slot = center;
    }
    output
}

#[test]
fn detects_a_centered_filter_reading_the_next_sample() {
    let original = [0; 5];
    let changed = [0, 0, 0, 35, 0];
    assert_eq!(centered_quadratic(&changed).get(2), Some(&Some(12 * 35)));
    assert_eq!(
        check_prefix(centered_quadratic, &original, &changed, 3),
        Err(PrefixViolation::Changed { index: 2 })
    );
}

#[test]
fn rejects_missing_decision_slots() {
    assert_eq!(
        check_prefix(|_: &[i16]| vec![0], &[1, 2], &[1, 3], 1),
        Err(PrefixViolation::OutputLength {
            expected: 2,
            actual: 1
        })
    );
}

#[test]
fn detects_a_filter_whose_output_depends_on_stream_length() {
    assert_eq!(
        check_prefix(
            |inputs: &[i16]| vec![inputs.len(); inputs.len()],
            &[1, 2],
            &[1, 3],
            1
        ),
        Err(PrefixViolation::Changed { index: 0 })
    );
}

#[test]
fn rejects_pairs_that_differ_before_the_cutoff() {
    assert_eq!(
        check_prefix(trailing_sum, &[1, 2], &[9, 2], 1),
        Err(PrefixViolation::InvalidPrefix)
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Event {
    Decision,
    Released(bool),
}

fn released_counts(events: &[Event]) -> Vec<Option<usize>> {
    let mut positives = 0;
    events
        .iter()
        .map(|event| match event {
            Event::Decision => Some(positives),
            Event::Released(label) => {
                positives += usize::from(*label);
                None
            }
        })
        .collect()
}

#[test]
fn moving_a_release_later_preserves_earlier_predictions() {
    use Event::{Decision, Released};
    let original = [Decision, Decision, Released(true), Decision];
    let delayed = [Decision, Decision, Decision, Released(true), Decision];
    assert_eq!(
        released_counts(&original),
        [Some(0), Some(0), None, Some(1)]
    );
    assert_eq!(
        released_counts(&delayed),
        [Some(0), Some(0), Some(0), None, Some(1)]
    );
    assert_eq!(
        check_prefix(released_counts, &original, &delayed, 2),
        Ok(())
    );
    let leaks = |events: &[Event]| {
        let any_positive = events.contains(&Released(true));
        events
            .iter()
            .map(|event| (*event == Decision).then_some(any_positive))
            .collect()
    };
    let changed_label = [Decision, Decision, Released(false), Decision];
    assert_eq!(
        check_prefix(leaks, &original, &changed_label, 2),
        Err(PrefixViolation::Changed { index: 0 })
    );
}

proptest! {
    #[test]
    fn trailing_fixture_is_invariant_at_every_cutoff(
        pairs in prop::collection::vec((any::<i16>(), any::<i16>()), 1..32),
    ) {
        let original: Vec<_> = pairs.iter().map(|&(value, _)| value).collect();
        for end in 1..=pairs.len() {
            let changed: Vec<_> = pairs.iter().enumerate().map(|(index, &(value, replacement))|
                if index < end { value } else { replacement }
            ).collect();
            prop_assert_eq!(check_prefix(trailing_sum, &original, &changed, end), Ok(()));
        }
    }
}
