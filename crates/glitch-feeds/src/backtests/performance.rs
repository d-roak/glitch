//! Dimensionless reporting statistics over the native paper ledger.
#![allow(
    clippy::float_arithmetic,
    clippy::disallowed_types,
    reason = "reporting ratios and annualization use f64"
)]

use serde::Serialize;

use super::{HOUR_MS, Metrics};

const HOURS_PER_YEAR: f64 = 365.0 * 24.0;
const SHORT: &str = "Requires more consecutive hourly equity observations.";
const NO_TRADES: &str = "No completed round trips.";
type Measure = Result<f64, &'static str>;

#[derive(Serialize)]
pub(crate) struct Metric {
    key: &'static str,
    label: &'static str,
    value: Option<f64>,
    unit: &'static str,
    score: Option<f64>,
    bound_low: f64,
    bound_high: f64,
    reason: Option<&'static str>,
}

impl Metric {
    fn new(
        key: &'static str,
        label: &'static str,
        unit: &'static str,
        (bound_low, bound_high): (f64, f64),
        value: Measure,
    ) -> Self {
        let value = value.and_then(|number| {
            if number.is_finite() {
                Ok(number)
            } else {
                Err("Result is outside the numeric range.")
            }
        });
        Self {
            key,
            label,
            value: value.ok(),
            unit,
            score: value.ok().map(|number| {
                let fraction = (number - bound_low) / (bound_high - bound_low);
                (if key == "max_drawdown" {
                    1.0 - fraction
                } else {
                    fraction
                })
                .clamp(0.0, 1.0)
            }),
            bound_low,
            bound_high,
            reason: value.err(),
        }
    }
}

fn equity_metrics(run: &Metrics) -> Result<[Measure; 6], &'static str> {
    let ([first, rest @ ..], Some(last)) = (run.equity.as_slice(), run.equity.last()) else {
        return Err(SHORT);
    };
    if rest.is_empty()
        || run
            .equity
            .iter()
            .zip(rest)
            .any(|(a, b)| b.t.checked_sub(a.t) != Some(HOUR_MS))
    {
        return Err(SHORT);
    }
    let equity: Vec<f64> = run
        .equity
        .iter()
        .filter_map(|point| point.v.as_f64())
        .collect();
    if equity.len() != run.equity.len()
        || equity
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return Err("Requires positive, finite equity.");
    }
    let initial = first.v.as_f64().ok_or(SHORT)?;
    let terminal = last.v.as_f64().ok_or(SHORT)?;
    let net = terminal / initial - 1.0;
    let mut peak = initial;
    let mut drawdown: f64 = 0.0;
    for &value in &equity {
        peak = peak.max(value);
        drawdown = drawdown.max(1.0 - value / peak);
    }
    let returns: Vec<_> = equity
        .iter()
        .zip(equity.iter().skip(1))
        .map(|(a, b)| b / a - 1.0)
        .collect();
    let hours = (last.t - first.t) as f64 / HOUR_MS as f64;
    let mean = returns.iter().sum::<f64>() / hours;
    let sharpe = if hours < 2.0 {
        Err(SHORT)
    } else {
        let squared = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>();
        ratio(
            mean * HOURS_PER_YEAR.sqrt(),
            (squared / (hours - 1.0)).sqrt(),
            "Hourly returns have zero variance.",
        )
    };
    let downside = returns.iter().map(|r| r.min(0.0).powi(2)).sum::<f64>();
    let sortino = if hours < 2.0 {
        Err(SHORT)
    } else {
        ratio(
            mean * HOURS_PER_YEAR.sqrt(),
            (downside / hours).sqrt(),
            "No negative hourly returns.",
        )
    };
    let calmar = if hours < 2.0 {
        Err(SHORT)
    } else {
        ratio(
            (net.ln_1p() * HOURS_PER_YEAR / hours).exp_m1(),
            drawdown,
            "No drawdown.",
        )
    };
    let fees = run.fills.iter().try_fold(0.0, |sum, fill| {
        let fee = fill.get("fee")?;
        let amount = fee.as_f64().or_else(|| fee.as_str()?.parse::<f64>().ok())?;
        (amount.is_finite() && amount >= 0.0).then_some(sum + amount)
    });
    let stress = fees
        .map(|fees| net - fees / initial)
        .ok_or("Recorded fill fees are missing or invalid.");
    Ok([Ok(net), Ok(drawdown), sharpe, sortino, calmar, stress])
}

fn ratio(numerator: f64, denominator: f64, reason: &'static str) -> Measure {
    if denominator == 0.0 {
        Err(reason)
    } else {
        Ok(numerator / denominator)
    }
}

fn trade_metrics(run: &Metrics) -> [Measure; 2] {
    if run.summary.trades == 0 {
        return [Err(NO_TRADES); 2];
    }
    let pnls: Vec<_> = run
        .closed_pnl
        .iter()
        .filter_map(serde_json::Number::as_f64)
        .collect();
    if pnls.len() as u64 != run.summary.trades || pnls.iter().any(|pnl| !pnl.is_finite()) {
        return [Err("Net PnL is missing for one or more completed round trips."); 2];
    }
    let wins = pnls.iter().filter(|pnl| **pnl > 0.0).count();
    let gains = pnls.iter().map(|pnl| pnl.max(0.0)).sum();
    let losses = pnls.iter().map(|pnl| -pnl.min(0.0)).sum();
    [
        Ok(wins as f64 / pnls.len() as f64),
        ratio(gains, losses, "No losing round trips."),
    ]
}

pub(super) fn calculate(run: &Metrics) -> Vec<Metric> {
    let [net, drawdown, sharpe, sortino, calmar, stress] =
        equity_metrics(run).unwrap_or_else(|reason| [Err(reason); 6]);
    let [win_rate, profit_factor] = trade_metrics(run);
    [
        ("net_return", "Net return", "percent", (-0.25, 0.25), net),
        (
            "max_drawdown",
            "Max drawdown",
            "percent",
            (0.0, 0.30),
            drawdown,
        ),
        ("sharpe", "Sharpe", "ratio", (-1.0, 3.0), sharpe),
        ("sortino", "Sortino", "ratio", (-1.0, 4.0), sortino),
        ("calmar", "Calmar", "ratio", (-1.0, 3.0), calmar),
        ("win_rate", "Win rate", "percent", (0.0, 1.0), win_rate),
        (
            "profit_factor",
            "Profit factor",
            "ratio",
            (0.0, 3.0),
            profit_factor,
        ),
        (
            "double_fee_return",
            "2× fee return",
            "percent",
            (-0.25, 0.25),
            stress,
        ),
    ]
    .into_iter()
    .map(|(key, label, unit, bounds, value)| Metric::new(key, label, unit, bounds, value))
    .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Number, json};

    use super::*;
    use crate::{
        Result,
        backtests::{Point, Summary},
    };

    fn recorded(equity: &[i64], pnls: &[i64]) -> Metrics {
        Metrics {
            summary: Summary {
                net_return: 0.into(),
                max_drawdown: 0.into(),
                trades: pnls.len() as u64,
                sharpe: None,
                metrics: Vec::new(),
            },
            equity: (0_i64..)
                .zip(equity)
                .map(|(i, v)| Point {
                    t: i * HOUR_MS,
                    v: Number::from(*v),
                })
                .collect(),
            drawdown: Vec::new(),
            fills: vec![json!({"fee": "0.75"}), json!({"fee": 0.25})],
            closed_pnl: pnls.iter().copied().map(Number::from).collect(),
        }
    }

    fn metric<'a>(metrics: &'a [Metric], key: &str) -> Result<&'a Metric> {
        metrics
            .iter()
            .find(|metric| metric.key == key)
            .ok_or_else(|| format!("missing {key}").into())
    }

    #[test]
    fn computes_each_metric_with_fixed_scores() -> Result<()> {
        let metrics = calculate(&recorded(&[100, 110, 99], &[5, 0, -2]));
        for (key, expected, score) in [
            ("net_return", -0.01, 0.48),
            ("max_drawdown", 0.1, 2.0 / 3.0),
            ("sharpe", 0.0, 0.25),
            ("sortino", 0.0, 0.2),
            ("calmar", -10.0, 0.0),
            ("win_rate", 1.0 / 3.0, 1.0 / 3.0),
            ("profit_factor", 2.5, 2.5 / 3.0),
            ("double_fee_return", -0.02, 0.46),
        ] {
            let item = metric(&metrics, key)?;
            assert!(
                (item.value.ok_or("missing value")? - expected).abs() < 1e-10,
                "{key}"
            );
            assert!(
                (item.score.ok_or("missing score")? - score).abs() < 1e-10,
                "{key}"
            );
            assert!(item.reason.is_none());
        }
        let metrics = calculate(&recorded(&[100, 200], &[8, -1]));
        assert_eq!(metric(&metrics, "net_return")?.score, Some(1.0));
        assert_eq!(metric(&metrics, "max_drawdown")?.score, Some(1.0));
        assert_eq!(metric(&metrics, "profit_factor")?.score, Some(1.0));
        Ok(())
    }

    #[test]
    fn undefined_values_have_reasons_and_no_scores() -> Result<()> {
        let short = calculate(&recorded(&[100], &[]));
        for item in short {
            assert!(item.value.is_none() && item.score.is_none() && item.reason.is_some());
        }
        let mut flat = recorded(&[100, 100, 100], &[1]);
        flat.fills.push(json!({}));
        let metrics = calculate(&flat);
        for (key, reason) in [
            ("sharpe", "Hourly returns have zero variance."),
            ("sortino", "No negative hourly returns."),
            ("calmar", "No drawdown."),
            ("profit_factor", "No losing round trips."),
            (
                "double_fee_return",
                "Recorded fill fees are missing or invalid.",
            ),
        ] {
            let item = metric(&metrics, key)?;
            assert_eq!(item.reason, Some(reason));
            assert!(item.value.is_none() && item.score.is_none());
        }
        flat.closed_pnl.clear();
        let metrics = calculate(&flat);
        assert!(metric(&metrics, "win_rate")?.reason.is_some());
        assert_eq!(metric(&metrics, "net_return")?.value, Some(0.0));
        assert_eq!(metric(&metrics, "max_drawdown")?.value, Some(0.0));
        let metrics = calculate(&recorded(&[100, 80], &[-1]));
        assert_eq!(metric(&metrics, "win_rate")?.value, Some(0.0));
        assert_eq!(metric(&metrics, "profit_factor")?.value, Some(0.0));
        Ok(())
    }
}
