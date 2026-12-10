//! Static exports of native runner evidence from a settled, read-only snapshot.

use std::{
    fmt::{self, Write as _},
    fs::{self, File},
    io::{self, Write as _},
    path::Path,
};

use glitch_stats::metrics::{MetricKind, MetricReport};
use glitch_store::{Record, Registry, Table};

use super::{html_text, markdown_text};
use crate::{
    evidence::{Evidence, unverified},
    runner::{Declaration, read_declaration, read_outcomes, validate_evaluator_digest},
    {Cell, Outcome},
};

pub const USAGE: &str = "glitch-lab report RUN_ID --registry SNAPSHOT [--code-sha256 HASH] [--html PATH | --out PATH] [--md PATH]";
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Usage: {USAGE}")]
    Usage,
    #[error("run {0} has no supported native declaration with trial metadata")]
    MissingDeclaration(i64),
    #[error("report exceeds 2 MiB")]
    Size,
    #[error("output already exists: {0}")]
    OutputExists(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Registry(#[from] glitch_store::Error),
    #[error(transparent)]
    Study(#[from] crate::StudyError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl From<fmt::Error> for Error {
    fn from(_: fmt::Error) -> Self {
        Self::Size
    }
}

pub fn command(args: &[String]) -> Result<(), Error> {
    let Some((id, options)) = args.split_first() else {
        return Err(Error::Usage);
    };
    let id = id
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or(Error::Usage)?;
    let (mut registry, mut code, mut html, mut md) = (None, None, None, None);
    for option in options.chunks(2) {
        let [key, value] = option else {
            return Err(Error::Usage);
        };
        let slot = match key.as_str() {
            "--registry" => &mut registry,
            "--code-sha256" => &mut code,
            "--html" | "--out" => &mut html,
            "--md" => &mut md,
            _ => return Err(Error::Usage),
        };
        if value.is_empty() || value.starts_with('-') || slot.replace(value.as_str()).is_some() {
            return Err(Error::Usage);
        }
    }

    let run = Run::open(Path::new(registry.ok_or(Error::Usage)?), id, code)?;
    let default = format!("reports/lab/tearsheets/{id}.html");
    if html.is_none() && md.is_none() {
        fs::create_dir_all("reports/lab/tearsheets")?;
        html = Some(default.as_str());
    }

    let mut exports = Vec::new();
    for (path, format) in [(html, Format::Html), (md, Format::Markdown)] {
        let Some(path) = path else { continue };
        let output = Path::new(path);
        match output.symlink_metadata() {
            Ok(_) => return Err(Error::OutputExists(path.into())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let name = output.file_name().ok_or(Error::Usage)?;
        let parent = output.parent().filter(|path| !path.as_os_str().is_empty());
        let target = parent.unwrap_or(Path::new(".")).canonicalize()?.join(name);
        if exports.iter().any(|(path, _)| path == &target) {
            return Err(Error::Usage);
        }
        exports.push((target, run.render(format)?));
    }
    for (path, content) in exports {
        File::create_new(path)?.write_all(content.as_bytes())?;
    }
    Ok(())
}

struct Run {
    row: Record,
    declaration: Declaration<Vec<Cell>>,
    outcomes: Vec<Outcome>,
    evidence: Evidence,
}

impl Run {
    fn open(path: &Path, id: i64, current: Option<&str>) -> Result<Self, Error> {
        if let Some(hash) = current {
            validate_evaluator_digest(hash)?;
        }
        let mock = crate::seed_mock::is_marked_registry(path)?;
        if mock {
            crate::seed_mock::require_marker(path.canonicalize()?.parent().ok_or(Error::Usage)?)?;
        }
        let registry = Registry::open_ro(path)?;
        let row = registry
            .get(Table::Runs, id)?
            .ok_or(Error::MissingDeclaration(id))?;
        let declaration = read_declaration(&row)?.ok_or(Error::MissingDeclaration(id))?;
        let outcomes = read_outcomes(&row, &declaration, &registry.records(Table::RunEvents)?)?;
        let stale = current != Some(declaration.evaluator_sha256.as_str());
        Ok(Self {
            row,
            declaration,
            outcomes,
            evidence: unverified(stale, mock),
        })
    }

    fn render(&self, format: Format) -> Result<String, Error> {
        let mut report = Report {
            format,
            body: String::new(),
        };
        report.start(self.row.id)?;
        let badge = self.evidence.label();
        match format {
            Format::Html => writeln!(report, "<p><strong>{}</strong></p>", html_text(&badge))?,
            Format::Markdown => writeln!(report, "**{}**\n", markdown_text(&badge))?,
        }
        report.line(self.evidence.reason())?;
        report.line("live_eligible: false")?;

        let declared = self.declaration.cells.len();
        let pending = declared - self.outcomes.len();
        let (mut completed, mut unavailable, mut untestable) = (0, 0, 0);
        for outcome in &self.outcomes {
            match outcome {
                Outcome::Completed { .. } => completed += 1,
                Outcome::Unavailable { .. } => unavailable += 1,
                Outcome::Untestable { .. } => untestable += 1,
            }
        }
        report.heading("Trial counts")?;
        if pending > 0 {
            report.line("INCOMPLETE")?;
        }
        report.line(&format!(
            "{declared} declared / {completed} completed / failed unknown / {unavailable} unavailable / {untestable} untestable / inherited unknown / {pending} pending"
        ))?;
        if matches!(format, Format::Html) {
            for (status, count) in [
                ("Completed", completed),
                ("Unavailable", unavailable),
                ("Untestable", untestable),
                ("Pending", pending),
            ] {
                let width = count as u128 * 240 / declared as u128;
                writeln!(
                    report,
                    "<p>{status} ({count}) <svg aria-hidden=\"true\" width=\"240\" height=\"10\"><rect width=\"{width}\" height=\"10\"></rect></svg></p>"
                )?;
            }
        }

        report.heading("Declaration and environment")?;
        report.line(&format!(
            "Declared at (Unix ms): {}",
            self.row.created_at_ms
        ))?;
        report.line(&format!("Declaration SHA-256: {}", self.row.payload_sha256))?;
        report.line(&format!(
            "Evaluator SHA-256: {}",
            self.declaration.evaluator_sha256
        ))?;
        report.line("Runner v1 records an evaluator digest. File-level changes and runtime environment are unavailable.")?;

        report.heading("Trials and data coverage")?;
        report.line("Coverage intervals are declared, half-open, and in Unix milliseconds. Gaps within these intervals are unknown.")?;
        for (index, cell) in self.declaration.cells.iter().enumerate() {
            report.trial(cell, self.outcomes.get(index))?;
        }

        report.heading("What this cannot establish")?;
        report.line("Previously inspected history cannot become an untouched holdout. New prospective evidence is required to establish consistency beyond historical results.")?;
        report.line("Completed evaluations do not establish profitability. Causal decisions and explicit fees, slippage and funding must be verified against the original evidence.")?;
        report.line("Trial counts describe runner cells. A pending cell may have interrupted attempts, and runner v1 does not establish a comparable ranking across cells.")?;
        report.finish()
    }
}

#[derive(Clone, Copy)]
enum Format {
    Html,
    Markdown,
}

struct Report {
    format: Format,
    body: String,
}

impl fmt::Write for Report {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > MAX_BYTES - self.body.len() {
            return Err(fmt::Error);
        }
        self.body.push_str(text);
        Ok(())
    }
}

impl Report {
    fn start(&mut self, id: i64) -> fmt::Result {
        match self.format {
            Format::Html => writeln!(self, "<!doctype html>
<html lang=\"en\"><head><meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">
<title>Run {id}</title>
<style>body{{margin:2rem auto;max-width:65rem;padding:0 1rem}}p{{white-space:pre-wrap;overflow-wrap:anywhere}}rect{{fill:#45727f}}</style>
</head><body><main><h1>Run {id}</h1>"),
            Format::Markdown => writeln!(self, "# Run {id}\n"),
        }
    }

    fn heading(&mut self, title: &str) -> fmt::Result {
        match self.format {
            Format::Html => writeln!(self, "<h2>{}</h2>", html_text(title)),
            Format::Markdown => writeln!(self, "## {}\n", markdown_text(title)),
        }
    }

    fn line(&mut self, value: &str) -> fmt::Result {
        match self.format {
            Format::Html => writeln!(self, "<p>{}</p>", html_text(value)),
            Format::Markdown => writeln!(self, "- {}", markdown_text(value)),
        }
    }

    fn trial(&mut self, cell: &Cell, outcome: Option<&Outcome>) -> Result<(), Error> {
        match self.format {
            Format::Html => writeln!(self, "<h3>{}</h3>", html_text(&cell.id))?,
            Format::Markdown => writeln!(self, "### {}\n", markdown_text(&cell.id))?,
        }
        let data = &cell.dataset;
        let coverage = data.coverage_ms();
        self.line(&format!(
            "Dataset: {} [{}, {})",
            data.id(),
            coverage.start,
            coverage.end
        ))?;
        self.line(&format!("Data SHA-256: {}", data.content_sha256()))?;
        self.line(&format!(
            "Data provenance SHA-256: {}",
            data.provenance_sha256()
        ))?;
        match outcome {
            None => self.line("Pending")?,
            Some(Outcome::Unavailable { reason }) => {
                self.line("Unavailable")?;
                self.line(reason)?;
            }
            Some(Outcome::Untestable { reason }) => {
                self.line("Untestable")?;
                self.line(reason)?;
            }
            Some(Outcome::Completed { metrics }) => {
                self.line("Completed")?;
                if let Some(value) = metrics.get("engine_metrics_v1") {
                    let metrics: MetricReport = serde_json::from_value(value.clone())?;
                    self.line("Reported engine statistics and costs are descriptive only.")?;
                    for entry in metrics.metrics {
                        let metric = entry.metric;
                        let value = match metric.kind {
                            MetricKind::Decimal => glitch_num::Dec::parse(&metric.value)
                                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?
                                .to_canonical_string(),
                            _ => metric.value,
                        };
                        self.line(&format!("{}: {value} {}", metric.name, metric.unit))?;
                    }
                } else {
                    self.line("Versioned engine statistics and costs unavailable.")?;
                }
            }
        }
        if matches!(self.format, Format::Markdown) {
            writeln!(self)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<String, Error> {
        if matches!(self.format, Format::Html) {
            writeln!(self, "</main></body></html>")?;
        }
        Ok(self.body)
    }
}

#[cfg(test)]
#[path = "run_test.rs"]
mod tests;
