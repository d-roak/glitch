//! Optional diagnostics from completed paper outcomes. Each panel keeps its own
//! coverage, and display rounding never feeds back into the study.

use std::{collections::BTreeMap, fmt::Write as _};

use glitch_num::{Dec, RoundingMode::HalfEven};
use serde::Deserialize;
use serde_json::Value;

use crate::tearsheet::html_text;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    Analysed,
    Filtered,
    Passed,
    Executed,
}

impl Stage {
    const ALL: [Self; 4] = [Self::Analysed, Self::Filtered, Self::Passed, Self::Executed];

    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Analysed => ("analysed", "Analysed"),
            Self::Filtered => ("filtered", "Filtered"),
            Self::Passed => ("passed", "Passed"),
            Self::Executed => ("executed", "Executed (paper)"),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    time_ms: u64,
    token: String,
    stage: Stage,
    reason: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Marker {
    Entry,
    Exit,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    time_ms: u64,
    value: String,
    marker: Option<Marker>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Baseline {
    metric: String,
    strategy: String,
    baseline: String,
}

pub(super) fn render(metrics: &Value) -> Result<String, std::fmt::Error> {
    let mut html = "<h3>Paper diagnostics</h3>".to_owned();
    let start = html.len();
    if let Some(points) = field::<Vec<Point>>(&metrics["equity_usdc"])
        && let Some(values) = values(&points)
    {
        if let Some(chart) = line_chart("Equity (USDC)", &points, &values) {
            html.push_str(&chart);
        }
        let drawdowns = drawdowns(&values);
        if let Some(drawdowns) = drawdowns
            && let Some(chart) = line_chart("Drawdown (%)", &points, &drawdowns)
        {
            html.push_str(&chart);
        }
    }
    if let Some(rows) =
        field::<Vec<Decision>>(&metrics["decisions"]).filter(|rows| !rows.is_empty())
    {
        decisions(&mut html, &rows)?;
    }
    for (field_name, title) in [
        ("price_impact_bps", "Price impact (bps)"),
        ("fill_slippage_bps", "Fill slippage (bps)"),
    ] {
        if let Some(samples) = field::<Vec<String>>(&metrics[field_name])
            && let Some(counts) = bps_bins(&samples)
        {
            bars(&mut html, title, counts)?;
        }
    }
    if let Some(tokens) = metrics["token_prices"].as_object() {
        let charts: String = tokens
            .iter()
            .filter_map(|(token, series)| {
                let points = field::<Vec<Point>>(series)?;
                line_chart(token, &points, &values(&points)?)
            })
            .collect();
        if !charts.is_empty() {
            html.push_str(
                "<h4>Token prices</h4><p>Markers denote simulated entries and exits.</p>",
            );
            html.push_str(&charts);
        }
    }
    if let Some(baseline) = field::<Baseline>(&metrics["null_baseline"])
        && !baseline.metric.trim().is_empty()
        && Dec::parse(&baseline.strategy).is_ok()
        && Dec::parse(&baseline.baseline).is_ok()
    {
        write!(
            html,
            "<h4>Null-baseline comparison</h4><table><caption>{}</caption><tbody>\
         <tr><th scope=\"row\">Strategy</th><td>{}</td></tr>\
         <tr><th scope=\"row\">Null baseline</th><td>{}</td></tr></tbody></table>",
            html_text(&baseline.metric),
            html_text(&baseline.strategy),
            html_text(&baseline.baseline),
        )?;
    }
    if html.len() == start {
        html.push_str("<p>No supported diagnostic fields in this outcome.</p>");
    }
    Ok(html)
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

fn line_chart(name: &str, points: &[Point], values: &[Dec]) -> Option<String> {
    let start = points.first()?.time_ms;
    let end = points.last()?.time_ms;
    let low = values.iter().min_by(|a, b| a.compare(b))?;
    let high = values.iter().max_by(|a, b| a.compare(b))?;
    let range = high.checked_sub(low).ok()?;
    let height = Dec::parse("136").ok()?;
    let name = html_text(name);
    let mut line = Vec::new();
    let mut markers = String::new();
    for (point, value) in points.iter().zip(values) {
        let x = 12 + u128::from(point.time_ms - start) * 616 / u128::from((end - start).max(1));
        let y = if high.compare(low).is_eq() {
            80
        } else {
            let from_top = high.checked_sub(value).ok()?;
            let fraction = from_top.div_round(&range, -8, HalfEven).ok()?;
            12 + fraction
                .mul_round(&height, 0, HalfEven)
                .ok()?
                .to_canonical_string()
                .parse::<u32>()
                .ok()?
        };
        line.push(format!("{x},{y}"));
        let (class, label) = match point.marker {
            Some(Marker::Entry) => ("entry", "Entry"),
            Some(Marker::Exit) => ("exit", "Exit"),
            None if points.len() == 1 => ("", "Recorded point"),
            None => continue,
        };
        write!(markers, "<circle class=\"{class}\" cx=\"{x}\" cy=\"{y}\" r=\"5\"><title>{label}</title></circle>").ok()?;
    }
    Some(format!(
        "<figure><figcaption>{name}</figcaption><svg role=\"img\" aria-label=\"{name}\" viewBox=\"0 0 640 160\">\
         <polyline points=\"{}\"/>{markers}</svg><p>{} to {} · {start}–{end} Unix ms · {} points</p></figure>",
        line.join(" "),
        low.to_canonical_string(),
        high.to_canonical_string(),
        points.len()
    ))
}

fn decisions(html: &mut String, rows: &[Decision]) -> std::fmt::Result {
    html.push_str("<h4>Decision log</h4><form class=\"decisions\"><fieldset><legend>Filter by recorded stage</legend>\
         <label><input type=\"radio\" name=\"stage\" value=\"all\" checked> Show all</label>");
    for stage in Stage::ALL {
        let (key, _) = stage.labels();
        write!(
            html,
            "<label><input type=\"radio\" name=\"stage\" value=\"{key}\"> Show {key}</label>"
        )?;
    }
    html.push_str(
        "</fieldset><div class=\"table-scroll\"><table><thead><tr>\
         <th scope=\"col\">Unix ms</th><th scope=\"col\">Token</th><th scope=\"col\">Stage</th>\
         <th scope=\"col\">Reason</th></tr></thead>",
    );
    // Preserve the recorded order across stage changes.
    let mut reasons = BTreeMap::new();
    for row in rows {
        let (key, label) = row.stage.labels();
        let reason = row
            .reason
            .as_deref()
            .filter(|reason| !reason.trim().is_empty());
        write!(
            html,
            "<tbody class=\"{key}\"><tr><td>{}</td><td>{}</td><td>{label}</td><td>{}</td></tr></tbody>",
            row.time_ms,
            html_text(&row.token),
            html_text(reason.unwrap_or("—")),
        )?;
        if matches!(row.stage, Stage::Filtered) {
            *reasons
                .entry(reason.unwrap_or("Reason unavailable"))
                .or_insert(0) += 1;
        }
    }
    html.push_str("</table></div></form>");
    if !reasons.is_empty() {
        bars(html, "Rejection reasons", reasons)?;
    }
    Ok(())
}

fn bars<'a>(
    html: &mut String,
    title: &str,
    bins: impl IntoIterator<Item = (&'a str, usize)>,
) -> std::fmt::Result {
    let bins: Vec<_> = bins.into_iter().collect();
    let max = bins.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1);
    write!(html, "<h4>{title}</h4><ul class=\"histogram\">")?;
    for (label, n) in bins {
        let width = n.saturating_mul(120) / max;
        write!(
            html,
            "<li>{} <svg aria-hidden=\"true\" width=\"120\" height=\"10\"><rect width=\"{width}\" height=\"10\"/></svg> {n}</li>",
            html_text(label)
        )?;
    }
    html.push_str("</ul>");
    Ok(())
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
