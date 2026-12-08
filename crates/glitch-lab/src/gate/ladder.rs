use std::{cmp::Ordering, ops::Range};

use serde::Serialize;

use super::{Dec, Period, number, total, window_returns};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Rule {
    AlwaysLong,
    #[serde(rename = "sma_2_8")]
    Sma2_8,
    #[serde(rename = "sma_4_16")]
    Sma4_16,
    #[serde(rename = "momentum_4")]
    Momentum4,
    #[serde(rename = "mean_reversion_8")]
    MeanReversion8,
    #[serde(rename = "breakout_8")]
    Breakout8,
    RandomDirection,
}

pub(super) const RULES: [Rule; 7] = [
    Rule::AlwaysLong,
    Rule::Sma2_8,
    Rule::Sma4_16,
    Rule::Momentum4,
    Rule::MeanReversion8,
    Rule::Breakout8,
    Rule::RandomDirection,
];
pub(super) const TRIALS: u32 = RULES.len() as u32;

impl Rule {
    fn side(self, opens: &[f64], seed: &mut u32) -> Option<i8> {
        let current = *opens.last()?;
        let sign = |ordering| match ordering {
            Ordering::Less => -1,
            Ordering::Equal => 0,
            Ordering::Greater => 1,
        };
        let direction = |reference: f64| current.partial_cmp(&reference).map(sign);
        let sma = |fast, slow| {
            let Some(start) = opens.len().checked_sub(slow) else {
                return Some(0);
            };
            let slow_prices = opens.get(start..)?;
            let fast_prices = slow_prices.get(slow - fast..)?;
            mean(fast_prices)?
                .partial_cmp(&mean(slow_prices)?)
                .map(sign)
        };
        match self {
            Self::AlwaysLong => Some(1),
            Self::Sma2_8 => sma(2, 8),
            Self::Sma4_16 => sma(4, 16),
            Self::Momentum4 => opens
                .last_chunk::<5>()
                .map_or(Some(0), |[reference, ..]| direction(*reference)),
            Self::MeanReversion8 => {
                let Some([past @ .., _]) = opens.last_chunk::<9>() else {
                    return Some(0);
                };
                let mean = mean(past)?;
                // Scale before squaring to avoid overflow in the variance.
                let scale = past.iter().copied().fold(current, f64::max);
                let variance = past
                    .iter()
                    .map(|price| ((price - mean) / scale).powi(2))
                    .sum::<f64>()
                    / 8.0;
                let distance = (current - mean) / scale;
                Some(if variance > 0.0 && distance.abs() > variance.sqrt() {
                    -sign(current.total_cmp(&mean))
                } else {
                    0
                })
            }
            Self::Breakout8 => {
                let Some([past @ .., _]) = opens.last_chunk::<9>() else {
                    return Some(0);
                };
                Some(i8::from(current > past.iter().copied().fold(0.0, f64::max)))
            }
            Self::RandomDirection => {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                Some(if *seed >> 31 == 0 { -1 } else { 1 })
            }
        }
    }
}

fn mean(prices: &[f64]) -> Option<f64> {
    let count = f64::from(u32::try_from(prices.len()).ok()?);
    let mean: f64 = prices.iter().map(|price| price / count).sum();
    mean.is_finite().then_some(mean)
}

pub(super) fn replay(prices: &[(Dec, Dec)]) -> Option<Vec<(Rule, Vec<Period>)>> {
    let opens = prices
        .iter()
        .map(|(open, _)| number(*open))
        .collect::<Option<Vec<_>>>()?;
    let zero = Dec::parse("0").ok()?;
    RULES
        .into_iter()
        .map(|rule| {
            let mut seed = 42;
            let periods = prices
                .array_windows::<3>()
                .enumerate()
                .map(|(index, [_, (open, cost), (close, _)])| {
                    let side = rule.side(opens.get(..=index)?, &mut seed)?;
                    Period::fill(side, *open, *close, *cost, zero)
                })
                .collect::<Option<Vec<_>>>()?;
            Some((rule, periods))
        })
        .collect()
}

#[derive(Serialize)]
pub(super) struct Comparison {
    pub(super) excess_net: String,
    candidate_net: String,
    candidate_net_by_window: Vec<String>,
    best_rule: Rule,
    best_rule_net: String,
    rules: Vec<Score>,
}

#[derive(Serialize)]
struct Score {
    rule: Rule,
    net: String,
    net_by_window: Vec<String>,
}

pub(super) fn compare(
    candidate: &[Dec],
    baselines: &[(Rule, Vec<Period>)],
    windows: &[Range<usize>],
) -> Option<Comparison> {
    let candidate_net = total(candidate.iter().copied())?;
    let mut scores = Vec::new();
    let mut best: Option<(Rule, Dec)> = None;
    for (rule, periods) in baselines {
        let by_window = window_returns(periods, windows)?;
        let net = total(by_window.iter().copied())?;
        if best.is_none_or(|(_, best_net)| net.compare(&best_net).is_gt()) {
            best = Some((*rule, net));
        }
        scores.push(Score {
            rule: *rule,
            net: net.to_canonical_string(),
            net_by_window: by_window
                .into_iter()
                .map(|net| net.to_canonical_string())
                .collect(),
        });
    }
    let (best_rule, best_net) = best?;
    Some(Comparison {
        excess_net: candidate_net
            .checked_sub(&best_net)
            .ok()?
            .to_canonical_string(),
        candidate_net: candidate_net.to_canonical_string(),
        candidate_net_by_window: candidate.iter().map(Dec::to_canonical_string).collect(),
        best_rule,
        best_rule_net: best_net.to_canonical_string(),
        rules: scores,
    })
}
