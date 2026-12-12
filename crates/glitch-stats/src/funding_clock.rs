use serde::{Deserialize, Serialize};

const HOUR_MS: u64 = 3_600_000;
const WINDOW_MS: u64 = 300_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Trial {
    #[serde(rename = "funding_before_5m_positive")]
    BeforePositive,
    #[serde(rename = "funding_before_5m_negative")]
    BeforeNegative,
    #[serde(rename = "funding_after_5m_positive")]
    AfterPositive,
    #[serde(rename = "funding_after_5m_negative")]
    AfterNegative,
}

pub const TRIALS: [Trial; 4] = [
    Trial::BeforePositive,
    Trial::BeforeNegative,
    Trial::AfterPositive,
    Trial::AfterNegative,
];

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub available_ms: u64,
    pub next_funding_ms: u64,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum ClockError {
    #[error(
        "need an hourly UTC funding schedule available at the decision in the same funding cycle"
    )]
    InvalidSchedule,
}

pub fn feature(decision_ms: u64, trial: Trial, schedule: Schedule) -> Result<i8, ClockError> {
    let next_ms = schedule.next_funding_ms;
    let previous_ms = next_ms
        .checked_sub(HOUR_MS)
        .ok_or(ClockError::InvalidSchedule)?;
    if !next_ms.is_multiple_of(HOUR_MS)
        || !(previous_ms..=decision_ms).contains(&schedule.available_ms)
        || decision_ms >= next_ms
    {
        return Err(ClockError::InvalidSchedule);
    }
    let before = i8::from(next_ms - decision_ms <= WINDOW_MS);
    let after = i8::from(decision_ms - previous_ms < WINDOW_MS);
    Ok(match trial {
        Trial::BeforePositive => before,
        Trial::BeforeNegative => -before,
        Trial::AfterPositive => after,
        Trial::AfterNegative => -after,
    })
}
