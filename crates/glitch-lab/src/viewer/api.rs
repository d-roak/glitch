use serde::Serialize;

#[derive(Serialize)]
pub(super) struct RunSummary {
    pub id: String,
    pub study: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy_id: Option<String>,
    pub evidence: String,
    pub recorded_trials: Option<usize>,
    pub declared_cells: Option<usize>,
    pub inherited_trials: &'static str,
}

#[derive(Serialize)]
pub(super) struct LedgerEntry {
    pub id: String,
    pub created_at_ms: String,
    // Preserve the registry's exact JSON text, including large integer values.
    pub payload_json: String,
}

impl From<glitch_store::Record> for LedgerEntry {
    fn from(row: glitch_store::Record) -> Self {
        Self {
            id: row.id.to_string(),
            created_at_ms: row.created_at_ms.to_string(),
            payload_json: row.payload_json,
        }
    }
}
