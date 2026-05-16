//! Stateful indicator evaluators. Each [`Indicator`] variant maps to an
//! [`IndicatorEvaluator`] that, given a stream of `(timestamp, input)`
//! pairs, emits a rolling result. Time-windowed indicators evict entries
//! older than `now - window` lazily on each push.
//!
//! Two indicators take more than one input. [`Indicator::PctChangeFrom`]
//! consumes both an `input` and a `reference` — the interpreter passes
//! the reference's latest numeric value into [`IndicatorEvaluator::evaluate`].
//! All other variants ignore the reference parameter.
//!
//! Each evaluator returns `None` until it has enough state to produce a
//! meaningful value (e.g. zscore needs ≥ 2 samples; pct_change needs at
//! least the window boundary).

use std::collections::VecDeque;

use chrono::{DateTime, Utc};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use crate::graph::Indicator;

/// Time-bounded ring buffer of `(timestamp, value)` samples. Old entries
/// are evicted lazily on `push`.
#[derive(Debug, Clone)]
pub struct WindowBuffer {
    window: chrono::Duration,
    entries: VecDeque<(DateTime<Utc>, Decimal)>,
}

impl WindowBuffer {
    fn from_literal(window: crate::DurationLiteral) -> Self {
        let secs = window.as_secs() as i64;
        Self {
            window: chrono::Duration::seconds(secs),
            entries: VecDeque::new(),
        }
    }

    fn push(&mut self, now: DateTime<Utc>, value: Decimal) {
        self.entries.push_back((now, value));
        let cutoff = now - self.window;
        while let Some(&(ts, _)) = self.entries.front() {
            if ts < cutoff {
                self.entries.pop_front();
            } else {
                break;
            }
        }
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn values(&self) -> impl Iterator<Item = Decimal> + '_ {
        self.entries.iter().map(|(_, v)| *v)
    }

    fn oldest(&self) -> Option<Decimal> {
        self.entries.front().map(|(_, v)| *v)
    }
}

#[derive(Debug, Clone)]
pub enum IndicatorEvaluator {
    Sma {
        buf: WindowBuffer,
    },
    /// Time-decay EMA: `alpha = 1 - exp(-dt / tau)`. `tau_secs` is the
    /// window in seconds. The first sample is emitted as-is.
    Ema {
        tau_secs: f64,
        last: Option<(DateTime<Utc>, Decimal)>,
    },
    RollingMax {
        buf: WindowBuffer,
    },
    RollingMin {
        buf: WindowBuffer,
    },
    PctChange {
        buf: WindowBuffer,
    },
    PctChangeFrom,
    Zscore {
        buf: WindowBuffer,
    },
}

impl IndicatorEvaluator {
    /// Build a fresh evaluator for an indicator definition.
    pub fn for_indicator(ind: &Indicator) -> Self {
        match ind {
            Indicator::Sma { window, .. } => Self::Sma {
                buf: WindowBuffer::from_literal(*window),
            },
            Indicator::Ema { window, .. } => Self::Ema {
                tau_secs: window.as_secs() as f64,
                last: None,
            },
            Indicator::RollingMax { window, .. } => Self::RollingMax {
                buf: WindowBuffer::from_literal(*window),
            },
            Indicator::RollingMin { window, .. } => Self::RollingMin {
                buf: WindowBuffer::from_literal(*window),
            },
            Indicator::PctChange { window, .. } => Self::PctChange {
                buf: WindowBuffer::from_literal(*window),
            },
            Indicator::PctChangeFrom { .. } => Self::PctChangeFrom,
            Indicator::Zscore { window, .. } => Self::Zscore {
                buf: WindowBuffer::from_literal(*window),
            },
        }
    }

    /// Evaluate at `now` given the latest `input` value (and optionally
    /// the latest `reference` value, used only by `pct_change_from`).
    /// Returns `None` while the indicator is still warming up.
    pub fn evaluate(
        &mut self,
        now: DateTime<Utc>,
        input: Decimal,
        reference: Option<Decimal>,
    ) -> Option<Decimal> {
        match self {
            Self::Sma { buf } => {
                buf.push(now, input);
                if buf.len() == 0 {
                    return None;
                }
                let n = Decimal::from(buf.len() as i64);
                let sum: Decimal = buf.values().sum();
                Some(sum / n)
            }
            Self::Ema { tau_secs, last } => {
                if let Some((prev_ts, prev_val)) = *last {
                    let dt_ms = (now - prev_ts).num_milliseconds();
                    if dt_ms <= 0 || *tau_secs <= 0.0 {
                        *last = Some((now, input));
                        return Some(input);
                    }
                    let dt_secs = dt_ms as f64 / 1000.0;
                    let alpha = 1.0 - (-dt_secs / *tau_secs).exp();
                    let alpha_dec = Decimal::from_f64_retain(alpha).unwrap_or(Decimal::ZERO);
                    let one_minus = Decimal::ONE - alpha_dec;
                    let ema = alpha_dec * input + one_minus * prev_val;
                    *last = Some((now, ema));
                    Some(ema)
                } else {
                    *last = Some((now, input));
                    Some(input)
                }
            }
            Self::RollingMax { buf } => {
                buf.push(now, input);
                buf.values().reduce(|a, b| if a >= b { a } else { b })
            }
            Self::RollingMin { buf } => {
                buf.push(now, input);
                buf.values().reduce(|a, b| if a <= b { a } else { b })
            }
            Self::PctChange { buf } => {
                buf.push(now, input);
                let oldest = buf.oldest()?;
                if oldest.is_zero() {
                    return None;
                }
                Some((input - oldest) / oldest)
            }
            Self::PctChangeFrom => {
                let r = reference?;
                if r.is_zero() {
                    return None;
                }
                Some((input - r) / r)
            }
            Self::Zscore { buf } => {
                buf.push(now, input);
                let n = buf.len();
                if n < 2 {
                    return None;
                }
                let n_dec = Decimal::from(n as i64);
                let sum: Decimal = buf.values().sum();
                let mean = sum / n_dec;
                let variance: Decimal = buf
                    .values()
                    .map(|v| {
                        let d = v - mean;
                        d * d
                    })
                    .sum::<Decimal>()
                    / n_dec;
                let std_f = variance.to_f64()?.sqrt();
                if !std_f.is_finite() || std_f == 0.0 {
                    return None;
                }
                let std = Decimal::from_f64_retain(std_f)?;
                Some((input - mean) / std)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DurationLiteral;
    use chrono::TimeZone;
    use std::str::FromStr;

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).single().unwrap()
    }

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn sma_averages_window() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::Sma {
            input: "x".into(),
            window: DurationLiteral::from_seconds(60),
        });
        assert_eq!(e.evaluate(ts(0), d("10"), None), Some(d("10")));
        assert_eq!(e.evaluate(ts(10), d("20"), None), Some(d("15")));
        assert_eq!(e.evaluate(ts(20), d("30"), None), Some(d("20")));
    }

    #[test]
    fn sma_drops_old_entries() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::Sma {
            input: "x".into(),
            window: DurationLiteral::from_seconds(60),
        });
        e.evaluate(ts(0), d("10"), None);
        e.evaluate(ts(30), d("20"), None);
        // 120s later — both prior samples evicted.
        let v = e.evaluate(ts(120), d("100"), None).unwrap();
        assert_eq!(v, d("100"));
    }

    #[test]
    fn rolling_max_picks_largest() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::RollingMax {
            input: "x".into(),
            window: DurationLiteral::from_seconds(3600),
        });
        e.evaluate(ts(0), d("100"), None);
        e.evaluate(ts(10), d("120"), None);
        let max = e.evaluate(ts(20), d("110"), None).unwrap();
        assert_eq!(max, d("120"));
    }

    #[test]
    fn rolling_max_evicts_outside_window() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::RollingMax {
            input: "x".into(),
            window: DurationLiteral::from_seconds(60),
        });
        e.evaluate(ts(0), d("200"), None);
        // 200 dominates the window initially, but falls off at t=70.
        let v = e.evaluate(ts(70), d("100"), None).unwrap();
        assert_eq!(v, d("100"));
    }

    #[test]
    fn rolling_min_picks_smallest() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::RollingMin {
            input: "x".into(),
            window: DurationLiteral::from_seconds(3600),
        });
        e.evaluate(ts(0), d("100"), None);
        let m = e.evaluate(ts(10), d("90"), None).unwrap();
        assert_eq!(m, d("90"));
    }

    #[test]
    fn pct_change_from_returns_relative_delta() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::PctChangeFrom {
            input: "x".into(),
            reference: "r".into(),
        });
        // Input below reference: negative delta.
        let v = e.evaluate(ts(0), d("90"), Some(d("100"))).unwrap();
        assert_eq!(v, d("-0.1"));
    }

    #[test]
    fn pct_change_from_none_without_reference() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::PctChangeFrom {
            input: "x".into(),
            reference: "r".into(),
        });
        assert_eq!(e.evaluate(ts(0), d("90"), None), None);
    }

    #[test]
    fn pct_change_emits_after_window_boundary() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::PctChange {
            input: "x".into(),
            window: DurationLiteral::from_seconds(60),
        });
        e.evaluate(ts(0), d("100"), None);
        let v = e.evaluate(ts(30), d("110"), None).unwrap();
        assert_eq!(v, d("0.1"));
    }

    #[test]
    fn ema_warms_and_decays() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::Ema {
            input: "x".into(),
            window: DurationLiteral::from_seconds(60),
        });
        let first = e.evaluate(ts(0), d("100"), None).unwrap();
        assert_eq!(first, d("100"));
        // After ~tau, the EMA moves toward the new value but not all the way.
        let v = e.evaluate(ts(60), d("200"), None).unwrap();
        assert!(v > d("100") && v < d("200"));
    }

    #[test]
    fn zscore_needs_two_samples() {
        let mut e = IndicatorEvaluator::for_indicator(&Indicator::Zscore {
            input: "x".into(),
            window: DurationLiteral::from_seconds(3600),
        });
        assert_eq!(e.evaluate(ts(0), d("10"), None), None);
        let v = e.evaluate(ts(10), d("20"), None).unwrap();
        // mean=15, std=5, z = (20-15)/5 = 1.
        assert_eq!(v, d("1"));
    }
}
