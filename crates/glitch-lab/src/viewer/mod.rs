//! Read-only HTTP views of a settled local lab registry snapshot.

mod api;
mod archive;
mod funnel;
mod http;
mod maker;
mod paper;
#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, fmt::Write as _, fs, io, net::SocketAddr, path::Path};

use glitch_store::{ArtifactStore, Registry, Table};
use glitch_web::WebBundle;
use serde_json::json;

use self::api::{LedgerEntry, RunSummary};

use crate::{
    compare::{Comparison, ComparisonError},
    evidence::{Badge, badge},
    runner::{Outcome, read_declaration, read_outcomes, validate_evaluator_digest},
    series_quality::Report,
    tearsheet::{self, html_text},
};

pub use http::parse_bind;
pub use maker::maker_competition_html;

pub const SERVE_USAGE: &str = "glitch-lab serve REGISTRY [--bind IP:PORT] [--code-sha256 HASH] [--comparison INPUT] [--series-archive INPUT] [--maker-competition INPUT] [--web-dir DIR]";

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
    let mut archive = None;
    let mut competition = None;
    let mut web_dir = None;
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
            "--series-archive" => &mut archive,
            "--maker-competition" => &mut competition,
            "--web-dir" => &mut web_dir,
            _ => return Err(ViewerError::Usage),
        };
        if slot.replace(value.as_str()).is_some() {
            return Err(ViewerError::Usage);
        }
    }
    let bind = parse_bind(bind.unwrap_or("127.0.0.1:8080"))?;
    let mut viewer = Viewer::open_with_archive(
        Path::new(registry),
        code,
        comparison.map(Path::new),
        archive.map(Path::new),
        competition.map(Path::new),
    )?;
    if let Some(web_dir) = web_dir {
        viewer.enable_web(Path::new(web_dir))?;
    }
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
    #[error(transparent)]
    Maker(#[from] crate::maker_report::Error),
}

pub struct Viewer {
    web: Option<WebBundle>,
    api: BTreeMap<&'static str, String>,
    index: String,
    run_index: String,
    feeds_placeholder: String,
    jobs_placeholder: String,
    runs: BTreeMap<i64, String>,
    ledger: String,
    comparison: Option<String>,
    series_quality: Option<String>,
    maker_competition: Option<String>,
    funnel: String,
}

impl Viewer {
    /// Read and render once, then release the database before accepting requests.
    /// Keep a settled registry copy unchanged during this call.
    pub fn open(
        path: &Path,
        current_code_hash: Option<&str>,
        comparison_path: Option<&Path>,
    ) -> Result<Self, ViewerError> {
        Self::open_with_archive(path, current_code_hash, comparison_path, None, None)
    }

    fn open_with_archive(
        path: &Path,
        current_code_hash: Option<&str>,
        comparison_path: Option<&Path>,
        archive_path: Option<&Path>,
        competition_path: Option<&Path>,
    ) -> Result<Self, ViewerError> {
        if let Some(hash) = current_code_hash {
            validate_evaluator_digest(hash)?;
        }
        let registry = Registry::open_ro(path)?;
        let events = registry.records(Table::RunEvents)?;
        let mut runs = BTreeMap::new();
        let artifacts = ArtifactStore::new(path.with_file_name("artifacts"));
        let mut imported = BTreeMap::<String, Vec<(i64, &str)>>::new();
        let mut native = String::new();
        let mut summaries = Vec::new();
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
                    const TRIALS: &str = "Trials: see archived ledger index. Inherited trials: unknown. Live eligible: false.";
                    summaries.push(RunSummary {
                        id: id.to_string(),
                        study: Some(study.to_owned()),
                        evidence: "STALE",
                        recorded_trials: None,
                        declared_cells: None,
                        inherited_trials: "unknown",
                    });
                    let study = html_text(study);
                    imported
                        .entry(study.clone())
                        .or_default()
                        .push((id, TRIALS));
                    let body = format!(
                        "<p><strong class=\"badge stale\">STALE</strong> · Imported legacy study</p>\
         <p class=\"trials\">{TRIALS}</p>{}\
         <details><summary>Archive metadata and ledger index</summary><pre>{}</pre></details>",
                        archive::render(&payload, &artifacts)?,
                        html_text(&serde_json::to_string_pretty(&payload)?)
                    );
                    runs.insert(id, page_in("Runs", &format!("{study} · Run {id}"), &body));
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
            let badge_class = badge.to_ascii_lowercase();
            let id = row.id;
            let summary = RunSummary {
                id: id.to_string(),
                study: None,
                evidence: badge,
                recorded_trials: Some(outcomes.len()),
                declared_cells: Some(declaration.cells.len()),
                inherited_trials: "unknown",
            };
            let trials = summary.trial_label();
            summaries.push(summary);
            write!(
                native,
                "<tr><th scope=\"row\"><a href=\"/studies/run/{id}\">Study run {id}</a></th><td><strong class=\"badge {badge_class}\">{badge}</strong></td><td>{trials}</td></tr>"
            )?;
            let mut detail = format!(
                "<p><strong class=\"badge {badge_class}\">{badge}</strong> · {reason}</p><p class=\"trials\">{trials}</p>\
\
         <p>Frozen at {} Unix ms</p><p>Declaration SHA-256 <code>{}</code></p>\
\
         <p>Evaluator SHA-256 <code>{}</code></p>",
                row.created_at_ms, row.payload_sha256, declaration.evaluator_sha256
            );
            for (index, cell) in declaration.cells.iter().enumerate() {
                let outcome = outcomes.get(index);
                let raw = outcome.map(serde_json::to_string_pretty).transpose()?;
                write!(
                    detail,
                    "<section><h2>{}</h2><details><summary>Frozen inputs</summary><pre>{}</pre></details>",
                    html_text(&cell.id),
                    html_text(&serde_json::to_string_pretty(cell)?),
                )?;
                match outcome {
                    Some(Outcome::Completed { metrics }) => {
                        detail.push_str(&paper::render(&serde_json::to_value(metrics)?)?);
                        write!(
                            detail,
                            "<details><summary>Raw outcome</summary><pre>{}</pre></details>",
                            html_text(raw.as_deref().unwrap_or_default())
                        )?;
                    }
                    _ => write!(
                        detail,
                        "<pre>{}</pre>",
                        html_text(raw.as_deref().unwrap_or("Pending"))
                    )?,
                }
                detail.push_str("</section>");
            }
            runs.insert(id, page_in("Runs", &format!("Study run {id}"), &detail));
        }
        let mut index = String::new();
        if !native.is_empty() {
            write!(
                index,
                "<h2>Registry studies</h2>{STUDIES_TABLE}{native}</tbody></table></div>"
            )?;
        }
        if !imported.is_empty() {
            index.push_str("<h2>Imported studies</h2>");
            for (study, versions) in imported {
                write!(index, "<section><h3>{study}</h3>{STUDIES_TABLE}")?;
                for (id, trials) in versions.into_iter().rev() {
                    write!(
                        index,
                        "<tr><th scope=\"row\"><a href=\"/studies/run/{id}\">Run {id}</a></th><td><strong class=\"badge stale\">STALE</strong></td><td>{trials}</td></tr>"
                    )?;
                }
                index.push_str("</tbody></table></div></section>");
            }
        }
        if index.is_empty() {
            index.push_str("<p>No supported study runs in this snapshot.</p>");
        }
        let mut ledger =
            String::from("<p>Archived ledger entries in registry order. Live eligible: false.</p>");
        let trial_records = registry.records(Table::LedgerEntries)?;
        let funnel = page_in(
            "Funnel",
            "Hypothesis funnel",
            &funnel::render(&trial_records)?,
        );
        let inspections = registry.records(Table::Inspections)?;
        for (records, heading) in [
            (&trial_records, "Trial ledger"),
            (&inspections, "Inspection ledger"),
        ] {
            write!(ledger, "<h2>{heading}</h2>")?;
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
        let comparison_data = comparison_path
            .map(|path| Ok::<_, ViewerError>(Comparison::from_json(&fs::read(path)?)?))
            .transpose()?;
        let comparison = comparison_data.as_ref().map(tearsheet::html);
        let quality = archive_path.map(Report::read).transpose()?;
        let series_quality = quality.as_ref().map(render_series_quality).transpose()?;
        if series_quality.is_some() {
            index.push_str(r#"<p><a href="/studies/series-quality">Series quality</a></p>"#);
        }
        let maker_input = competition_path
            .map(crate::maker_report::Input::read)
            .transpose()?;
        let maker_report = maker_input
            .as_ref()
            .map(crate::maker_report::Input::report)
            .transpose()?;
        let maker_competition = maker_report.as_ref().map(maker::render).transpose()?;
        if maker_competition.is_some() {
            index.push_str(r#"<p><a href="/studies/maker-competition">Maker competition</a></p>"#);
        }

        let mut api = BTreeMap::from([
            (
                "studies",
                serde_json::to_string(&json!({
                    "runs": summaries,
                    "series_quality": quality.is_some(),
                    "maker_competition": maker_report.is_some(),
                }))?,
            ),
            (
                "runs",
                serde_json::to_string(&json!({
                    "runs": summaries.iter().rev().collect::<Vec<_>>(),
                }))?,
            ),
            (
                "ledger",
                serde_json::to_string(&json!({
                    "trials": trial_records.into_iter().map(LedgerEntry::from).collect::<Vec<_>>(),
                    "inspections": inspections.into_iter().map(LedgerEntry::from).collect::<Vec<_>>(),
                    "live_eligible": false,
                }))?,
            ),
        ]);
        if let Some(data) = comparison_data {
            api.insert("compare", serde_json::to_string(&data)?);
        }
        if let Some(data) = quality {
            api.insert("series-quality", serde_json::to_string_pretty(&data)?);
        }
        if let Some(data) = maker_report {
            api.insert("maker-competition", serde_json::to_string(&data)?);
        }
        let mut run_index = String::new();
        if runs.is_empty() {
            run_index.push_str("<p>No runs in this snapshot.</p>");
        } else {
            run_index.push_str("<div class=\"table-scroll\"><table><thead><tr><th>Registry run</th></tr></thead><tbody>");
            for id in runs.keys().rev() {
                write!(
                    run_index,
                    "<tr><td><a href=\"/studies/run/{id}\">Run {id}</a></td></tr>"
                )?;
            }
            run_index.push_str("</tbody></table></div>");
        }
        Ok(Self {
            web: None,
            api,
            index: page("Studies", &index),
            run_index: page("Runs", &run_index),
            feeds_placeholder: page_in(
                "Feeds",
                "Data feeds",
                "<p>Feed coverage is not configured.</p>",
            ),
            jobs_placeholder: page("Jobs", "<p>Feed jobs are not configured.</p>"),
            runs,
            ledger: page("Ledger", &ledger),
            comparison,
            series_quality,
            maker_competition,
            funnel,
        })
    }

    /// Export the same self-contained funnel page served at /studies/funnel.
    pub fn funnel_html(&self) -> &str {
        &self.funnel
    }

    /// Serve the pre-rendered snapshot synchronously until the process is stopped.
    pub fn serve(&self, bind: SocketAddr, keep_running: impl FnMut() -> bool) -> io::Result<()> {
        http::serve(self, bind, keep_running)
    }

    fn enable_web(&mut self, path: &Path) -> io::Result<()> {
        self.web = Some(WebBundle::load(path)?);
        Ok(())
    }

    fn get(&self, path: &str) -> Option<&str> {
        match path {
            "/" | "/studies" | "/studies/" => return Some(&self.index),
            "/feeds" => return Some(&self.feeds_placeholder),
            "/jobs" => return Some(&self.jobs_placeholder),
            _ => {}
        }
        let path = path
            .strip_prefix("/studies/")
            .or_else(|| path.strip_prefix('/'))?;
        match path {
            "runs" => Some(&self.run_index),
            "funnel" => Some(self.funnel_html()),
            "ledger" => Some(&self.ledger),
            "compare" => self.comparison.as_deref(),
            "series-quality" => self.series_quality.as_deref(),
            "maker-competition" => self.maker_competition.as_deref(),
            _ => self
                .runs
                .get(&path.strip_prefix("run/")?.parse().ok()?)
                .map(String::as_str),
        }
    }
}

const STUDIES_TABLE: &str = "<div class=\"table-scroll\"><table><thead><tr><th>Run</th><th>Evidence</th><th>Trial record</th></tr></thead><tbody>";

const HOST_MARKER: &str = "<span class=\"host\">Local snapshot</span>";

fn page(title: &str, body: &str) -> String {
    page_in(title, title, body)
}

fn page_in(active: &str, title: &str, body: &str) -> String {
    let mut nav = String::new();
    for (name, url) in [
        ("Feeds", "/feeds"),
        ("Studies", "/studies/"),
        ("Runs", "/studies/runs"),
        ("Ledger", "/studies/ledger"),
        ("Jobs", "/jobs"),
        ("Compare", "/studies/compare"),
        ("Funnel", "/studies/funnel"),
    ] {
        let current = if active == name {
            " aria-current=\"page\""
        } else {
            ""
        };
        nav.push_str(&format!("<a href=\"{url}\"{current}>{name}</a>"));
    }
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title} · Glitch Lab</title>\
         <style>{}</style></head>\
         <body><aside><a class=\"brand\" href=\"/\">Glitch <span>Lab</span></a>\
         <nav aria-label=\"Research views\">{nav}</nav></aside>\
         <header>{HOST_MARKER}<span class=\"badge safe\">Research only</span><strong>Live eligible: false</strong></header>\
         <main><h1>{title}</h1>{body}</main></body></html>",
        include_str!("style.css")
    )
}

fn render_series_quality(report: &Report) -> Result<String, ViewerError> {
    Ok(page(
        "Series quality",
        &format!(
            "<pre>{}</pre>",
            html_text(&serde_json::to_string_pretty(report)?)
        ),
    ))
}
