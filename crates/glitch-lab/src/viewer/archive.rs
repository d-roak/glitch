//! Present verified artifacts in the formats retained by the legacy importer.

use std::collections::BTreeMap;

use glitch_num::Dec;
use glitch_store::ArtifactStore;
use serde_json::{Value, json};

use super::paper;

pub(super) fn reports(payload: &Value, store: &ArtifactStore) -> Vec<Value> {
    let study = payload["study_id"].as_str().unwrap_or_default();
    payload["artifacts"].as_array().into_iter().flatten().filter_map(|file| {
        let (source, digest) = file["source_path"].as_str().zip(file["sha256"].as_str())?;
        let name = source.rsplit('/').next().unwrap_or_default();
        let notes = study == "polymarket-scenarios-001" && name == "polymarket-scenarios-001.md";
        if !notes
            && !name.ends_with("-results.json")
            && !name.ends_with("-report.json")
            && !name.ends_with("-result.json")
            && !matches!(name, "results.json" | "result.json" | "summary.json")
        {
            return None;
        }
        let Ok(bytes) = store.get(digest) else {
            return Some(json!({"source": source, "report": {"kind": "unavailable", "message": "Archived report unavailable or failed integrity check"}}));
        };
        if notes {
            let notes = String::from_utf8_lossy(&bytes);
            return Some(json!({"source": source, "report": {"kind": "scenarios", "notes": notes, "rows": scenarios(&notes)}}));
        }
        let Ok(report) = serde_json::from_slice::<Value>(&bytes) else {
            return Some(json!({"source": source, "report": {"kind": "unavailable", "message": "Archived report is unreadable JSON"}}));
        };
        let report = match study {
            "ibs-001" | "carry-001" | "unit-sol-001" => json!({"kind": "cases", "groups": [cases(None, &report)]}),
            "unit-carry-001" => {
                let groups = report.get("results").and_then(Value::as_object).into_iter().flatten()
                    .map(|(market, result)| cases(Some(market), result)).collect::<Vec<_>>();
                json!({"kind": "cases", "groups": groups})
            }
            _ if report.get("evidence").and_then(Value::as_str) == Some("synthetic_accounting_only") => {
                json!({"kind": "synthetic", "rows": synthetic_checks(&report)})
            }
            _ => json!({"kind": "paper", "diagnostics": paper::report(&report)}),
        };
        Some(json!({"source": source, "report": report}))
    }).collect()
}

fn scenarios(notes: &str) -> Vec<[&str; 3]> {
    notes
        .lines()
        .skip_while(|line| *line != "| Case | Result | Remark |")
        .skip(2)
        .map_while(|line| line.strip_prefix('|')?.strip_suffix('|'))
        .filter_map(|row| {
            let mut cells = row.split('|').map(str::trim);
            let (Some(case), Some(result), Some(remark), None) =
                (cells.next(), cells.next(), cells.next(), cells.next())
            else {
                return None;
            };
            Some([case, result, remark])
        })
        .collect()
}

fn cases(market: Option<&str>, report: &Value) -> Value {
    let rows = [
        ("base", "Base"),
        ("stress", "Stress"),
        ("delay", "Delay"),
        ("zero_positive_funding", "Zero positive funding"),
    ]
    .into_iter()
    .filter_map(|(key, label)| {
        let case = report.get(key)?;
        let stats = case.get("statistics").unwrap_or(case);
        Some([
            label,
            decimal(&stats["return_pct"]),
            decimal(&stats["drawdown_pct"]),
        ])
    })
    .collect::<Vec<_>>();
    json!({"market": market, "status": report["status"].as_str(), "rows": rows})
}

fn decimal(value: &Value) -> &str {
    value
        .as_str()
        .filter(|text| Dec::parse(text).is_ok())
        .unwrap_or("Unavailable")
}

fn synthetic_checks(report: &Value) -> Vec<(&str, usize, usize)> {
    let mut checks = BTreeMap::<_, (usize, usize)>::new();
    for case in report["cases"].as_array().into_iter().flatten() {
        if let Some((kind, passed)) = case["kind"].as_str().zip(case["checks_passed"].as_bool()) {
            let (total, successes) = checks.entry(kind).or_default();
            *total += 1;
            *successes += usize::from(passed);
        }
    }
    checks
        .into_iter()
        .map(|(kind, (total, successes))| (kind, successes, total))
        .collect()
}
