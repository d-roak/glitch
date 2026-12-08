use serde::Serialize;

#[derive(Serialize)]
pub(super) struct RunSummary {
    pub id: String,
    pub study: Option<String>,
    pub evidence: &'static str,
    pub recorded_trials: Option<usize>,
    pub declared_cells: Option<usize>,
    pub inherited_trials: &'static str,
}

impl RunSummary {
    pub fn trial_label(&self) -> String {
        let trials = match self.recorded_trials.zip(self.declared_cells) {
            Some((recorded, declared)) => {
                format!("{recorded} recorded / {declared} declared cells")
            }
            None => "see archived ledger index".into(),
        };
        format!(
            "Trials: {trials}. Inherited trials: {}. Live eligible: false.",
            self.inherited_trials
        )
    }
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
