//! Read-only HTTP views of a settled local lab registry snapshot.

mod http;
#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, fmt::Write as _, fs, io, net::SocketAddr, path::Path};

use glitch_store::{Registry, Table};

use crate::{
    compare::{Comparison, ComparisonError},
    evidence::{Badge, badge},
    runner::{read_declaration, read_outcomes, validate_evaluator_digest},
    tearsheet::{self, html_text},
};

pub use http::parse_bind;

pub const SERVE_USAGE: &str =
    "glitch-lab serve REGISTRY [--bind IP:PORT] [--code-sha256 HASH] [--comparison INPUT]";

pub fn serve_command(
    args: &[String],
    keep_running: impl FnMut() -> bool,
) -> Result<(), ViewerError> {
    let Some((registry, options)) = args
        .split_first()
        .filter(|(path, _)| !path.starts_with('-'))
    else {
        return Err(ViewerError::Usage);
    };
    let mut bind = None;
    let mut code = None;
    let mut comparison = None;
    for option in options.chunks(2) {
        let [key, value] = option else {
            return Err(ViewerError::Usage);
        };
        if value.starts_with('-') {
            return Err(ViewerError::Usage);
        }
        let slot = match key.as_str() {
            "--bind" => &mut bind,
            "--code-sha256" => &mut code,
            "--comparison" => &mut comparison,
            _ => return Err(ViewerError::Usage),
        };
        if slot.replace(value.as_str()).is_some() {
            return Err(ViewerError::Usage);
        }
    }
    let bind = parse_bind(bind.unwrap_or("127.0.0.1:8080"))?;
    let viewer = Viewer::open(Path::new(registry), code, comparison.map(Path::new))?;
    Ok(viewer.serve(bind, keep_running)?)
}

#[derive(Debug, thiserror::Error)]
pub enum ViewerError {
    #[error("Usage: {SERVE_USAGE}")]
    Usage,
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Registry(#[from] glitch_store::Error),
    #[error(transparent)]
    Study(#[from] crate::StudyError),
    #[error(transparent)]
    Comparison(#[from] ComparisonError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Format(#[from] std::fmt::Error),
}

pub struct Viewer {
    index: String,
    runs: BTreeMap<i64, String>,
    ledger: String,
    comparison: Option<String>,
}

impl Viewer {
    /// Read and render once, then release the database before accepting requests.
    /// Keep a settled registry copy unchanged during this call.
    pub fn open(
        path: &Path,
        current_code_hash: Option<&str>,
        comparison_path: Option<&Path>,
    ) -> Result<Self, ViewerError> {
        if let Some(hash) = current_code_hash {
            validate_evaluator_digest(hash)?;
        }
        let registry = Registry::open_ro(path)?;
        let events = registry.records(Table::RunEvents)?;
        let mut runs = BTreeMap::new();
        let mut list = String::new();
        for row in registry.records(Table::Runs)? {
            let Some(declaration) = read_declaration(&row)? else {
                let payload: serde_json::Value = serde_json::from_str(&row.payload_json)?;
                if payload
                    .get("provenance")
                    .and_then(serde_json::Value::as_str)
                    == Some("imported_legacy")
                    && payload
                        .get("schema_version")
                        .and_then(serde_json::Value::as_u64)
                        == Some(1)
                    && payload
                        .get("live_eligible")
                        .and_then(serde_json::Value::as_bool)
                        == Some(false)
                    && let Some(study) = payload.get("study_id").and_then(serde_json::Value::as_str)
                {
                    let id = row.id;
                    let study = html_text(study);
                    let trials = "Trials: see archived ledger index. Inherited trials: unknown. Live eligible: false.";
                    write!(
                        list,
                        r#"<li><a href="/run/{id}">{study} · Run {id}</a> <strong>STALE</strong><p>{trials}</p></li>"#
                    )?;
                    let body = format!(
                        "<p><strong>STALE</strong> · Imported legacy study</p><p>{trials}</p><pre>{}</pre>",
                        html_text(&serde_json::to_string_pretty(&payload)?)
                    );
                    runs.insert(id, page(&format!("{study} · Run {id}"), &body));
                }
                continue;
            };
            let outcomes = read_outcomes(&row, &declaration, &events)?;
            let (badge, reason) = badge(
                &declaration.evaluator_sha256,
                current_code_hash.unwrap_or_default(),
                false,
                None,
                0,
            );
            let badge = match badge {
                Badge::Stale => "STALE",
                Badge::Exploratory => "EXPLORATORY",
                Badge::Prospective => "PROSPECTIVE",
                Badge::Synthetic => "SYNTHETIC",
            };
            let id = row.id;
            let trials = format!(
                "Trials: {} recorded / {} declared cells. Inherited trials: unknown. Live eligible: false.",
                outcomes.len(),
                declaration.cells.len()
            );
            write!(
                list,
                "<li><a href=\"/run/{id}\">Run {id}</a> <strong>{badge}</strong><p>{trials}</p></li>"
            )?;
            let mut detail = format!(
                "<p><strong>{badge}</strong> · {reason}</p><p>{trials}</p>\
                 <p>Frozen at {} Unix ms</p><p>Declaration SHA-256 <code>{}</code></p>\
                 <p>Evaluator SHA-256 <code>{}</code></p>",
                row.created_at_ms, row.payload_sha256, declaration.evaluator_sha256
            );
            for (index, cell) in declaration.cells.iter().enumerate() {
                let outcome = outcomes
                    .get(index)
                    .map(serde_json::to_string_pretty)
                    .transpose()?;
                write!(
                    detail,
                    "<section><h2>{}</h2><details><summary>Frozen inputs</summary><pre>{}</pre></details><pre>{}</pre></section>",
                    html_text(&cell.id),
                    html_text(&serde_json::to_string_pretty(cell)?),
                    html_text(outcome.as_deref().unwrap_or("Pending")),
                )?;
            }
            runs.insert(id, page(&format!("Run {id}"), &detail));
        }
        let index = if list.is_empty() {
            page("Runs", "<p>No supported study runs in this snapshot.</p>")
        } else {
            page("Runs", &format!("<ul>{list}</ul>"))
        };
        let mut ledger =
            String::from("<p>Archived ledger entries in registry order. Live eligible: false.</p>");
        for (table, heading) in [
            (Table::LedgerEntries, "Trial ledger"),
            (Table::Inspections, "Inspection ledger"),
        ] {
            write!(ledger, "<h2>{heading}</h2>")?;
            let records = registry.records(table)?;
            if records.is_empty() {
                ledger.push_str("<p>No entries.</p>");
            }
            for row in records {
                write!(
                    ledger,
                    "<section><h3>Entry {} · {} Unix ms</h3><pre>{}</pre></section>",
                    row.id,
                    row.created_at_ms,
                    html_text(&row.payload_json)
                )?;
            }
        }
        let comparison = comparison_path
            .map(|path| {
                Ok::<_, ViewerError>(tearsheet::html(&Comparison::from_json(&fs::read(path)?)?))
            })
            .transpose()?;
        Ok(Self {
            index,
            runs,
            ledger: page("Ledger", &ledger),
            comparison,
        })
    }

    /// Serve the pre-rendered snapshot synchronously until the process is stopped.
    pub fn serve(&self, bind: SocketAddr, keep_running: impl FnMut() -> bool) -> io::Result<()> {
        http::serve(self, bind, keep_running)
    }

    fn get(&self, path: &str) -> Option<&str> {
        match path {
            "/" => Some(&self.index),
            "/ledger" => Some(&self.ledger),
            "/compare" => self.comparison.as_deref(),
            _ => self
                .runs
                .get(&path.strip_prefix("/run/")?.parse().ok()?)
                .map(String::as_str),
        }
    }
}

fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title} · Glitch Lab</title>\
         <style>body{{font:1rem system-ui;max-width:68rem;margin:2rem auto;padding:0 1rem}}\
         nav,section,li{{border-bottom:1px solid #888;padding:.6rem 0}}\
         pre,code{{white-space:pre-wrap;overflow-wrap:anywhere}} a{{margin-right:.5rem}}</style></head>\
         <body><nav aria-label=\"Research views\"><a href=\"/\">Runs</a><a href=\"/compare\">Compare</a>\
         <a href=\"/ledger\">Ledger</a></nav><main><h1>{title}</h1>{body}</main></body></html>"
    )
}
