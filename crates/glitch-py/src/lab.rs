use std::fs;

use glitch_lab::{
    compare::{Comparison, leaderboard::command as leaderboard},
    registry_command, tearsheet,
    viewer::{SERVE_USAGE, serve_command},
};
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::json;

const COMPARE_USAGE: &str = "glitch-lab compare INPUT [--json]";
const REPORT_USAGE: &str = "glitch-lab report INPUT [--format html|markdown] [--json]";

fn usage() -> String {
    let registry = registry_command::usage_lines()
        .collect::<Vec<_>>()
        .join("\n       ");
    format!(
        "Usage: {COMPARE_USAGE}\n       {REPORT_USAGE}\n       {}\n       {SERVE_USAGE}\n       {}\n       {registry}\n",
        tearsheet::run::USAGE,
        leaderboard::USAGE
    )
}

#[pyfunction]
pub(crate) fn lab_main(py: Python<'_>, argv: Vec<String>) -> PyResult<String> {
    if let [command, flag] = argv.as_slice()
        && matches!(flag.as_str(), "--help" | "-h")
        && let Some(help) = match command.as_str() {
            "compare" => Some(COMPARE_USAGE),
            "report" => {
                return Ok(format!(
                    "Usage: {REPORT_USAGE}\n       {}\n",
                    tearsheet::run::USAGE
                ));
            }
            "serve" => Some(SERVE_USAGE),
            _ => None,
        }
    {
        return Ok(format!("Usage: {help}\n"));
    }
    if let Some((command, args)) = argv.split_first()
        && command == "serve"
    {
        return serve(py, args);
    }
    run(&argv).map_err(|error| PyValueError::new_err(error.to_string()))
}

fn run(argv: &[String]) -> Result<String, Box<dyn std::error::Error>> {
    if let Some((command, options)) = argv.split_first()
        && let Some(result) = registry_command::dispatch(command, options)
    {
        return result;
    }
    if let Some((command, options)) = argv.split_first()
        && command == "leaderboard"
    {
        let output = leaderboard::run(options)?;
        return Ok(format!("{}\n", output.trim_end()));
    }
    if matches!(argv, [command] if command == "research-polymarket") {
        return crate::binary_scenarios::report();
    }
    if let [command, options @ ..] = argv
        && command == "report"
        && options.iter().skip(1).any(|arg| arg == "--registry")
    {
        tearsheet::run::command(options)?;
        return Ok(String::new());
    }
    let args: Vec<_> = argv.iter().map(String::as_str).collect();
    let (args, json_output) = match args.as_slice() {
        [rest @ .., "--json"] => (rest, true),
        args => (args, false),
    };
    let (path, report_format) = match args {
        [] | ["--help" | "-h"] if !json_output => {
            return Ok(usage());
        }
        ["compare", path] => (path, None),
        ["report", path] => (path, Some("html")),
        ["report", path, "--format", format @ ("html" | "markdown")] => (path, Some(*format)),
        _ => return Err(usage().trim_end().into()),
    };
    if path.starts_with('-') {
        return Err(
            "INPUT must be a local result file (prefix relative paths with ./ if needed)".into(),
        );
    }
    let comparison = Comparison::from_json(&fs::read(path)?)?;
    let content = match report_format {
        Some("html") => tearsheet::html(&comparison),
        _ => tearsheet::markdown(&comparison),
    };
    if json_output {
        let response = match report_format {
            Some(format) => serde_json::to_string(&json!({"format": format, "content": content}))?,
            None => serde_json::to_string(&comparison)?,
        };
        Ok(response + "\n")
    } else {
        Ok(content)
    }
}

fn serve(py: Python<'_>, args: &[String]) -> PyResult<String> {
    let mut interruption = Ok(());
    let served = serve_command(args, || {
        interruption = py.check_signals();
        interruption.is_ok()
    });
    interruption?;
    served.map_err(|error| PyValueError::new_err(error.to_string()))?;
    Ok(String::new())
}
