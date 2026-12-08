use serde::Serialize;

pub(crate) const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;
pub(crate) const LATENCY_SAMPLES: usize = 100;

#[derive(Clone, Copy)]
pub(crate) struct FetchedWindow {
    pub start: i64,
    pub end: i64,
    pub retrieved_at_ms: i64,
    pub source_rtt_ms: i64,
    // None is legacy dense evidence. Zero means no candle was observed.
    pub last_candle_end_ms: Option<i64>,
}

#[derive(Clone, Copy)]
pub(crate) struct Policy {
    pub interval: i64,
    pub static_archive: bool,
    pub follows: bool,
    pub max_lag_intervals: i64,
    pub stall_intervals: i64,
}

#[derive(Serialize)]
pub(crate) struct Freshness {
    pub follow_state: &'static str,
    pub last_scheduled_success_ms: Option<i64>,
    pub last_bucket_end: Option<i64>,
    pub data_age_seconds: Option<i64>,
    pub lag_intervals: Option<i64>,
    pub ingest_latency_p50_ms: Option<i64>,
    pub ingest_latency_p95_ms: Option<i64>,
    pub source_rtt_ms: Option<i64>,
    pub clock_skew: bool,
}

pub(crate) fn calculate(
    policy: Policy,
    now: i64,
    archived_end: Option<i64>,
    last_follow_success: Option<i64>,
    windows: &[FetchedWindow],
) -> Freshness {
    let step = policy.interval * MINUTE_MS;
    let mut clock_skew = archived_end.is_some_and(|end| end > now)
        || last_follow_success.is_some_and(|timestamp| timestamp > now);
    let mut end = archived_end.filter(|end| *end <= now);
    let mut valid = Vec::new();
    for window in windows {
        let close = window.end * MINUTE_MS;
        if window.retrieved_at_ms > now || window.retrieved_at_ms < close {
            clock_skew = true;
            continue;
        }
        end = end.max(
            window
                .last_candle_end_ms
                .or(Some(close))
                .filter(|end| *end > 0),
        );
        valid.push(window);
    }
    let age = end.map(|end| now - end);
    let follow_state = if policy.static_archive {
        "n/a"
    } else if !policy.follows {
        "not following"
    } else if last_follow_success
        .is_none_or(|last| last > now || now - last > policy.stall_intervals * step)
    {
        "stalled"
    } else if age.is_some_and(|age| age <= policy.max_lag_intervals * step) {
        "live"
    } else {
        "lagging"
    };
    let latest = valid.iter().max_by_key(|sample| sample.retrieved_at_ms);
    // Keep at most N distinct close times, with the earliest measured retrieval per close.
    let mut observations = std::collections::BTreeMap::new();
    for window in valid.iter() {
        let close = match window.last_candle_end_ms {
            Some(0) => continue,
            Some(close) => {
                let minute = close / MINUTE_MS;
                observations
                    .entry(minute)
                    .and_modify(|first: &mut i64| {
                        *first = (*first).min(window.retrieved_at_ms - close)
                    })
                    .or_insert(window.retrieved_at_ms - close);
                if observations.len() > LATENCY_SAMPLES {
                    let _oldest = observations.pop_first();
                }
                continue;
            }
            None => window.end,
        };
        let lower = (window.start + policy.interval)
            .max(window.end - (LATENCY_SAMPLES as i64 - 1) * policy.interval);
        let mut close = close;
        while close >= lower {
            if observations.len() == LATENCY_SAMPLES
                && observations
                    .first_key_value()
                    .is_some_and(|(oldest, _)| close < *oldest)
            {
                break;
            }
            let latency = window.retrieved_at_ms - close * MINUTE_MS;
            observations
                .entry(close)
                .and_modify(|first: &mut i64| *first = (*first).min(latency))
                .or_insert(latency);
            if observations.len() > LATENCY_SAMPLES {
                let _oldest = observations.pop_first();
            }
            close -= policy.interval;
        }
    }
    let mut latency: Vec<_> = observations.into_values().collect();
    latency.sort_unstable();
    Freshness {
        follow_state,
        last_scheduled_success_ms: last_follow_success.filter(|last| *last <= now),
        last_bucket_end: end,
        data_age_seconds: age.map(|age| age / 1000),
        lag_intervals: age.map(|age| age / step),
        ingest_latency_p50_ms: percentile(&latency, 50),
        ingest_latency_p95_ms: percentile(&latency, 95),
        source_rtt_ms: latest.map(|sample| sample.source_rtt_ms),
        clock_skew,
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct HistoryPoint {
    at_ms: i64,
    ingest_latency_ms: Option<i64>,
    data_age_seconds: i64,
}

impl HistoryPoint {
    fn new(at_ms: i64, close_ms: i64, ingest_latency_ms: Option<i64>) -> Self {
        Self {
            at_ms,
            ingest_latency_ms,
            data_age_seconds: (at_ms - close_ms) / 1000,
        }
    }
}

pub(crate) fn history(now: i64, windows: &[FetchedWindow]) -> Vec<HistoryPoint> {
    let start = now.saturating_sub(DAY_MS).max(0);
    let mut latest_close = None;
    let mut advances = Vec::new();
    for window in windows {
        let window_close = window.end * MINUTE_MS;
        let at = window.retrieved_at_ms;
        // Same evidence rule as `calculate`: zero means no candle was observed.
        let close = window.last_candle_end_ms.unwrap_or(window_close);
        if at < window_close || at > now || close <= 0 || close > at {
            continue;
        }
        if at < start {
            latest_close = latest_close.max(Some(close));
        } else {
            advances.push((at, std::cmp::Reverse(close)));
        }
    }
    // Process the newest close first when several windows share a timestamp.
    advances.sort_unstable();
    let mut points = Vec::new();
    for (at, std::cmp::Reverse(close)) in advances {
        if latest_close.is_some_and(|latest| close <= latest) {
            continue;
        }
        if points.is_empty()
            && at > start
            && let Some(previous) = latest_close
        {
            points.push(HistoryPoint::new(start, previous, None));
        }
        points.push(HistoryPoint::new(at, close, Some(at - close)));
        latest_close = Some(close);
    }
    if let Some(close) = latest_close {
        if points.is_empty() && start < now {
            points.push(HistoryPoint::new(start, close, None));
        }
        if points.last().is_none_or(|point| point.at_ms < now) {
            points.push(HistoryPoint::new(now, close, None));
        }
    }
    points
}

fn percentile(samples: &[i64], percent: usize) -> Option<i64> {
    samples
        .len()
        .checked_mul(percent)?
        .div_ceil(100)
        .checked_sub(1)
        .and_then(|index| samples.get(index).copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_uses_recorded_retrievals_and_ignores_repeats_and_skew() {
        let start = 100 * MINUTE_MS;
        let now = start + DAY_MS;
        let sample = |close, at| FetchedWindow {
            start: close - 1,
            end: close,
            retrieved_at_ms: at,
            source_rtt_ms: 10,
            last_candle_end_ms: None,
        };
        let windows = [
            sample(102, start + 125_000),
            sample(99, start - 30_000),
            sample(101, start + 62_000),
            sample(102, start + 130_000),
            sample(103, start + 150_000),
            sample(104, now + 1),
        ];
        assert_eq!(
            history(now, &windows),
            [
                HistoryPoint::new(start, 99 * MINUTE_MS, None),
                HistoryPoint::new(start + 62_000, 101 * MINUTE_MS, Some(2_000)),
                HistoryPoint::new(start + 125_000, 102 * MINUTE_MS, Some(5_000)),
                HistoryPoint::new(now, 102 * MINUTE_MS, None),
            ],
        );
        assert!(history(now, &[]).is_empty());
    }

    #[test]
    fn history_uses_the_observed_candle_close() {
        let now = 100 * MINUTE_MS + DAY_MS;
        let sample = |last_candle_end_ms| FetchedWindow {
            start: 200,
            end: 205,
            retrieved_at_ms: 206 * MINUTE_MS,
            source_rtt_ms: 10,
            last_candle_end_ms: Some(last_candle_end_ms),
        };
        assert!(history(now, &[sample(0)]).is_empty());
        assert_eq!(
            history(now, &[sample(203 * MINUTE_MS)]).first(),
            Some(&HistoryPoint::new(
                206 * MINUTE_MS,
                203 * MINUTE_MS,
                Some(3 * MINUTE_MS),
            )),
        );
    }

    #[test]
    fn following_transitions_and_recovery() {
        let policy = Policy {
            interval: 1,
            static_archive: false,
            follows: true,
            max_lag_intervals: 2,
            stall_intervals: 5,
        };
        let bucket = 100 * MINUTE_MS;
        let success = Some(bucket + 2000);
        let sample = |minutes| {
            calculate(
                policy,
                bucket + minutes * MINUTE_MS,
                Some(bucket),
                success,
                &[],
            )
        };
        assert_eq!(sample(1).follow_state, "live");
        assert_eq!(sample(3).follow_state, "lagging");
        assert_eq!(sample(6).follow_state, "stalled");
        let recovered = calculate(
            policy,
            bucket + 6 * MINUTE_MS,
            Some(bucket + 5 * MINUTE_MS),
            Some(bucket + 5 * MINUTE_MS + 2000),
            &[],
        );
        assert_eq!(recovered.follow_state, "live");
    }

    #[test]
    fn measures_first_retrieval_per_bucket_and_rejects_future_evidence() {
        let policy = Policy {
            interval: 1,
            static_archive: true,
            follows: false,
            max_lag_intervals: 2,
            stall_intervals: 5,
        };
        let windows = [
            FetchedWindow {
                start: 5,
                end: 7,
                retrieved_at_ms: 420_100,
                source_rtt_ms: 17,
                last_candle_end_ms: None,
            },
            FetchedWindow {
                start: 6,
                end: 7,
                retrieved_at_ms: 420_200,
                source_rtt_ms: 22,
                last_candle_end_ms: None,
            },
            FetchedWindow {
                start: 7,
                end: 8,
                retrieved_at_ms: 510_000,
                source_rtt_ms: 999,
                last_candle_end_ms: None,
            },
        ];
        let result = calculate(policy, 490_000, Some(500_000), None, &windows);
        assert!(result.clock_skew);
        assert_eq!(result.last_bucket_end, Some(420_000));
        assert_eq!(result.ingest_latency_p50_ms, Some(100));
        assert_eq!(result.ingest_latency_p95_ms, Some(60_100));
        assert_eq!(result.source_rtt_ms, Some(22));
    }
}
