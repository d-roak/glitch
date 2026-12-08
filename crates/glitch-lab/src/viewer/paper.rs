//! Optional diagnostics from completed paper outcomes. Each panel keeps its own
//! coverage, and display rounding never feeds back into the study.

use std::collections::BTreeMap;

use glitch_num::{Dec, RoundingMode::HalfEven};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    Analysed,
    Filtered,
    Passed,
    Executed,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    time_ms: u64,
    token: String,
    stage: Stage,
    reason: Option<String>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Marker {
    Entry,
    Exit,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Point {
    time_ms: u64,
    value: String,
    marker: Option<Marker>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Baseline {
    metric: String,
    strategy: String,
    baseline: String,
}

pub(super) fn report(metrics: &Value) -> Value {
    let mut charts = Vec::new();
    if let Some(points) = field::<Vec<Point>>(&metrics["equity_usdc"])
        && let Some(values) = values(&points)
    {
        if let Some(series) = series("Equity (USDC)", &points, &values) {
            charts.push(series);
        }
        if let Some(drawdowns) = drawdowns(&values)
            && let Some(series) = series("Drawdown (%)", &points, &drawdowns)
        {
            charts.push(series);
        }
    }
    let decisions = field::<Vec<Decision>>(&metrics["decisions"]).unwrap_or_default();
    let mut reasons = BTreeMap::new();
    for row in &decisions {
        if matches!(row.stage, Stage::Filtered) {
            let reason = row
                .reason
                .as_deref()
                .filter(|reason| !reason.trim().is_empty());
            *reasons
                .entry(reason.unwrap_or("Reason unavailable"))
                .or_insert(0) += 1;
        }
    }
    let mut histograms = Vec::new();
    if !reasons.is_empty() {
        histograms.push(
            json!({"title": "Rejection reasons", "bins": reasons.into_iter().collect::<Vec<_>>()}),
        );
    }
    for (field_name, title) in [
        ("price_impact_bps", "Price impact (bps)"),
        ("fill_slippage_bps", "Fill slippage (bps)"),
    ] {
        if let Some(samples) = field::<Vec<String>>(&metrics[field_name])
            && let Some(bins) = bps_bins(&samples)
        {
            histograms.push(json!({"title": title, "bins": bins}));
        }
    }
    let token_prices = metrics["token_prices"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(token, data)| {
            let points = field::<Vec<Point>>(data)?;
            series(token, &points, &values(&points)?)
        })
        .collect::<Vec<_>>();
    let baseline = field::<Baseline>(&metrics["null_baseline"]).filter(|baseline| {
        !baseline.metric.trim().is_empty()
            && Dec::parse(&baseline.strategy).is_ok()
            && Dec::parse(&baseline.baseline).is_ok()
    });
    json!({"charts": charts, "histograms": histograms, "token_prices": token_prices,
        "decisions": decisions, "baseline": baseline})
}

fn field<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    // Older reports may have unrelated metric shapes. Leave them in the raw outcome.
    serde_json::from_value(value.clone()).ok()
}

fn values(points: &[Point]) -> Option<Vec<Dec>> {
    if points
        .windows(2)
        .any(|pair| matches!(pair, [a, b] if a.time_ms >= b.time_ms))
    {
        return None;
    }
    points
        .iter()
        .map(|point| Dec::parse(&point.value).ok())
        .collect()
}

fn drawdowns(values: &[Dec]) -> Option<Vec<Dec>> {
    let zero = Dec::parse("0").ok()?;
    let hundred = Dec::parse("100").ok()?;
    let mut peak = *values.first()?;
    values
        .iter()
        .map(|value| {
            if value.compare(&peak).is_gt() {
                peak = *value;
            }
            if !peak.compare(&zero).is_gt() {
                return None;
            }
            value
                .checked_sub(&peak)
                .ok()?
                .div_round(&peak, -4, HalfEven)
                .ok()?
                .mul_round(&hundred, -2, HalfEven)
                .ok()
        })
        .collect()
}

fn series(title: &str, points: &[Point], values: &[Dec]) -> Option<Value> {
    let low = values.iter().min_by(|a, b| a.compare(b))?;
    let high = values.iter().max_by(|a, b| a.compare(b))?;
    let points = points.iter().zip(values).map(|(point, value)| json!({
        "time_ms": point.time_ms.to_string(), "value": value.to_canonical_string(), "marker": point.marker
    })).collect::<Vec<_>>();
    Some(
        json!({"title": title, "low": low.to_canonical_string(), "high": high.to_canonical_string(), "points": points}),
    )
}

fn bps_bins(samples: &[String]) -> Option<[(&'static str, usize); 5]> {
    if samples.is_empty() {
        return None;
    }
    let [negative, zero, positive] = ["-10", "0", "10"].map(Dec::parse);
    let (negative, zero, positive) = (negative.ok()?, zero.ok()?, positive.ok()?);
    let mut bins = [
        ("< -10", 0),
        ("[-10, 0)", 0),
        ("0", 0),
        ("(0, 10]", 0),
        ("> 10", 0),
    ];
    for sample in samples {
        let value = Dec::parse(sample).ok()?;
        let index = if value.compare(&negative).is_lt() {
            0
        } else if value.compare(&zero).is_lt() {
            1
        } else if value.compare(&zero).is_eq() {
            2
        } else if value.compare(&positive).is_le() {
            3
        } else {
            4
        };
        bins.get_mut(index)?.1 += 1;
    }
    Some(bins)
}
