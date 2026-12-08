use glitch_stats::funding_clock::{ClockError, Schedule, TRIALS, Trial, feature};

const HOUR: u64 = 3_600_000;
const BAR: u64 = 300_000;

#[test]
fn signed_indicators_switch_at_half_open_boundaries() {
    let schedule = Schedule {
        available_ms: HOUR,
        next_funding_ms: 2 * HOUR,
    };
    for (decision, expected) in [
        (HOUR, [0, 0, 1, -1]),
        (HOUR + BAR - 1, [0, 0, 1, -1]),
        (HOUR + BAR, [0, 0, 0, 0]),
        (2 * HOUR - BAR - 1, [0, 0, 0, 0]),
        (2 * HOUR - BAR, [1, -1, 0, 0]),
        (2 * HOUR - 1, [1, -1, 0, 0]),
    ] {
        assert_eq!(
            TRIALS.map(|trial| feature(decision, trial, schedule)),
            expected.map(Ok)
        );
    }

    let refreshed = Schedule {
        available_ms: 2 * HOUR,
        next_funding_ms: 3 * HOUR,
    };
    assert_eq!(feature(2 * HOUR, Trial::AfterPositive, refreshed), Ok(1));
}

#[test]
fn rejects_future_expired_and_inconsistent_schedules_for_all_trials() {
    for (decision, available_ms, next_funding_ms) in [
        (HOUR, HOUR + 1, 2 * HOUR),
        (2 * HOUR, HOUR, 2 * HOUR),
        (HOUR - 1, HOUR - 1, 2 * HOUR),
        (HOUR, HOUR, 2 * HOUR - 1),
        (0, 0, 0),
    ] {
        for trial in TRIALS {
            assert_eq!(
                feature(
                    decision,
                    trial,
                    Schedule {
                        available_ms,
                        next_funding_ms
                    }
                ),
                Err(ClockError::InvalidSchedule)
            );
        }
    }
}

#[test]
fn strict_schema_and_frozen_trial_names() -> Result<(), serde_json::Error> {
    for (trial, name) in TRIALS.into_iter().zip([
        "funding_before_5m_positive",
        "funding_before_5m_negative",
        "funding_after_5m_positive",
        "funding_after_5m_negative",
    ]) {
        let json = format!("\"{name}\"");
        assert_eq!(serde_json::to_string(&trial)?, json);
        assert_eq!(serde_json::from_str::<Trial>(&json)?, trial);
    }
    assert!(serde_json::from_str::<Trial>(r#""funding_before_10m_positive""#).is_err());
    assert!(
        serde_json::from_str::<Schedule>(
            r#"{"available_ms":0,"next_funding_ms":3600000,"other":0}"#
        )
        .is_err()
    );
    assert!(serde_json::from_str::<Schedule>(r#"{"available_ms":0}"#).is_err());
    Ok(())
}
