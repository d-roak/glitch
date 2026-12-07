//! Display adapters for the formats already retained by the legacy importer.

use std::{collections::BTreeMap, fmt::Write as _};

use glitch_num::Dec;
use glitch_store::ArtifactStore;
use serde_json::Value;

use crate::tearsheet::html_text;

use super::paper;

pub(super) fn render(payload: &Value, store: &ArtifactStore) -> Result<String, std::fmt::Error> {
    let study = payload["study_id"].as_str().unwrap_or_default();
    let mut html = String::new();
    for file in payload["artifacts"].as_array().into_iter().flatten() {
        let Some((source, digest)) = file["source_path"].as_str().zip(file["sha256"].as_str())
        else {
            continue;
        };
        let name = source.rsplit('/').next().unwrap_or_default();
        let notes = study == "polymarket-scenarios-001" && name == "polymarket-scenarios-001.md";
        if !notes
            && !name.ends_with("-results.json")
            && !name.ends_with("-report.json")
            && !name.ends_with("-result.json")
            && !matches!(name, "results.json" | "result.json" | "summary.json")
        {
            continue;
        }
        let source = html_text(source);
        let Ok(bytes) = store.get(digest) else {
            write!(
                html,
                "<p>Archived report unavailable or failed integrity check · {source}</p>"
            )?;
            continue;
        };
        if notes {
            polymarket_notes(&mut html, &String::from_utf8_lossy(&bytes))?;
            continue;
        }
        let Ok(report) = serde_json::from_slice::<Value>(&bytes) else {
            write!(html, "<p>Archived report is unreadable JSON · {source}</p>")?;
            continue;
        };
        write!(html, "<section><h2>{source}</h2>")?;
        match study {
            "ibs-001" | "carry-001" | "unit-sol-001" => cases(&mut html, &report)?,
            "unit-carry-001" => {
                if let Some(markets) = report.get("results").and_then(Value::as_object) {
                    for (market, result) in markets {
                        write!(html, "<h3>{}</h3>", html_text(market))?;
                        cases(&mut html, result)?;
                    }
                }
            }
            _ if report.get("evidence").and_then(Value::as_str)
                == Some("synthetic_accounting_only") =>
            {
                synthetic_checks(&mut html, &report)?;
            }
            _ => html.push_str(&paper::render(&report)?),
        }
        html.push_str("</section>");
    }
    if html.is_empty() {
        html.push_str("<p>No supported result report in this snapshot.</p>");
    }
    Ok(html)
}

fn polymarket_notes(html: &mut String, notes: &str) -> std::fmt::Result {
    html.push_str(
        "<section><h2>Polymarket synthetic diagnostics</h2>\
         <p><strong>SYNTHETIC</strong> · Accounting checks using invented inputs.</p>\
         <table><caption>Archived scenarios</caption><thead><tr><th scope=\"col\">Case</th>\
         <th scope=\"col\">Result</th><th scope=\"col\">Remark</th></tr></thead><tbody>",
    );
    // This committed report has one three-column scenario table.
    for block in notes
        .lines()
        .skip_while(|line| *line != "| Case | Result | Remark |")
        .skip(2)
    {
        let Some(row) = block
            .strip_prefix('|')
            .and_then(|row| row.strip_suffix('|'))
        else {
            break;
        };
        let mut cells = row.split('|').map(str::trim).map(html_text);
        if let (Some(case), Some(result), Some(remark), None) =
            (cells.next(), cells.next(), cells.next(), cells.next())
        {
            write!(
                html,
                "<tr><th scope=\"row\">{case}</th><td>{result}</td><td>{remark}</td></tr>"
            )?;
        }
    }
    write!(
        html,
        "</tbody></table><details><summary>Archived study notes</summary><pre>{}</pre></details></section>",
        html_text(notes),
    )
}

fn cases(html: &mut String, report: &Value) -> std::fmt::Result {
    if let Some(status) = report["status"].as_str() {
        write!(html, "<p>Archived result · {}</p>", html_text(status))?;
    }
    html.push_str(
        "<table><caption>Archived case comparison</caption><thead><tr>\
         <th scope=\"col\">Case</th><th scope=\"col\">Net return (%)</th>\
         <th scope=\"col\">Drawdown (%)</th></tr></thead><tbody>",
    );
    for (key, label) in [
        ("base", "Base"),
        ("stress", "Stress"),
        ("delay", "Delay"),
        ("zero_positive_funding", "Zero positive funding"),
    ] {
        let Some(case) = report.get(key) else {
            continue;
        };
        let statistics = case.get("statistics").unwrap_or(case);
        write!(
            html,
            "<tr><th scope=\"row\">{label}</th><td>{}</td><td>{}</td></tr>",
            decimal(&statistics["return_pct"]),
            decimal(&statistics["drawdown_pct"]),
        )?;
    }
    html.push_str(
        "</tbody></table><p>The archived case statistics contain no timestamped equity path.</p>",
    );
    Ok(())
}

fn decimal(value: &Value) -> String {
    value
        .as_str()
        .filter(|text| Dec::parse(text).is_ok())
        .map_or_else(|| "Unavailable".into(), html_text)
}

fn synthetic_checks(html: &mut String, report: &Value) -> std::fmt::Result {
    let mut checks = BTreeMap::<_, (usize, usize)>::new();
    for case in report["cases"].as_array().into_iter().flatten() {
        if let Some((kind, passed)) = case["kind"].as_str().zip(case["checks_passed"].as_bool()) {
            let (total, successes) = checks.entry(kind).or_default();
            *total += 1;
            *successes += usize::from(passed);
        }
    }
    html.push_str("<p><strong>SYNTHETIC</strong> · Accounting checks using invented inputs.</p>\
         <table><caption>Synthetic case checks</caption><thead><tr><th scope=\"col\">Case</th>\
         <th scope=\"col\">Checks passed</th><th scope=\"col\">Checks recorded</th></tr></thead><tbody>");
    for (kind, (total, successes)) in checks {
        write!(
            html,
            "<tr><th scope=\"row\">{}</th><td>{successes}</td><td>{total}</td></tr>",
            html_text(kind)
        )?;
    }
    html.push_str("</tbody></table>");
    Ok(())
}
