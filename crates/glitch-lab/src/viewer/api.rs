use glitch_store::Record;
use serde::Serialize;

use crate::{compare::Comparison, series_quality::Report};

#[derive(Serialize)]
pub(super) struct RunSummary {
    pub id: String,
    pub study: Option<String>,
    pub evidence: &'static str,
    pub recorded_trials: Option<usize>,
    pub declared_trials: Option<usize>,
}

#[derive(Serialize)]
struct LedgerEntry<'a> {
    id: String,
    created_at_ms: i64,
    // Preserve the archived payload verbatim, including fixed-point and large
    // integer values that would otherwise round-trip through browser numbers.
    payload_json: &'a str,
}

pub(super) struct Snapshot {
    studies: String,
    runs: String,
    ledger: String,
    compare: String,
    series_quality: String,
}

impl Snapshot {
    pub(super) fn new(
        mut summaries: Vec<RunSummary>,
        trials: &[Record],
        inspections: &[Record],
        comparison: Option<&Comparison>,
        series_quality: Option<&Report>,
        maker_competition_available: bool,
    ) -> Result<Self, serde_json::Error> {
        summaries.reverse();
        let runs = serde_json::to_string(&serde_json::json!({ "runs": summaries }))?;
        summaries.sort_by(|left, right| left.study.cmp(&right.study));
        let studies = serde_json::to_string(&serde_json::json!({
            "runs": summaries,
            "maker_competition_available": maker_competition_available,
        }))?;
        let ledger = serde_json::to_string(&serde_json::json!({
            "trials": ledger_entries(trials),
            "inspections": ledger_entries(inspections),
        }))?;
        Ok(Self {
            studies,
            runs,
            ledger,
            compare: serde_json::to_string(&comparison)?,
            series_quality: serde_json::to_string(&series_quality)?,
        })
    }

    pub(super) fn get(&self, path: &str) -> Option<&str> {
        Some(match path {
            "/studies" => &self.studies,
            "/runs" => &self.runs,
            "/ledger" => &self.ledger,
            "/compare" => &self.compare,
            "/series-quality" => &self.series_quality,
            _ => return None,
        })
    }
}

fn ledger_entries(records: &[Record]) -> Vec<LedgerEntry<'_>> {
    records
        .iter()
        .map(|row| LedgerEntry {
            id: row.id.to_string(),
            created_at_ms: row.created_at_ms,
            payload_json: &row.payload_json,
        })
        .collect()
}
