use std::fs;

use glitch_lab::{
    compare::Comparison,
    tearsheet,
    viewer::{SERVE_USAGE, serve_command},
};
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::json;

const USAGE: &str = "Usage: glitch-lab compare INPUT [--json]\n\
                     \x20      glitch-lab report INPUT [--format html|markdown] [--json]\n";

#[pyfunction]
pub(crate) fn lab_main(py: Python<'_>, argv: Vec<String>) -> PyResult<String> {
    if let Some((command, args)) = argv.split_first()
        && command == "serve"
    {
        return serve(py, args);
    }
    run(&argv).map_err(|error| PyValueError::new_err(error.to_string()))
}

fn run(argv: &[String]) -> Result<String, Box<dyn std::error::Error>> {
    let args: Vec<_> = argv.iter().map(String::as_str).collect();
    let (args, json_output) = match args.as_slice() {
        [rest @ .., "--json"] => (rest, true),
        args => (args, false),
    };
    let (path, report_format) = match args {
        [] | ["--help" | "-h"] if !json_output => {
            return Ok(format!("{USAGE}       {SERVE_USAGE}\n"));
        }
        ["compare", path] => (path, None),
        ["report", path] => (path, Some("html")),
        ["report", path, "--format", format @ ("html" | "markdown")] => (path, Some(*format)),
        _ => return Err(USAGE.trim_end().into()),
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
