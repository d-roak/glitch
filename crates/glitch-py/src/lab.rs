use std::{fs, path::Path};

use glitch_lab::{
    compare::Comparison,
    tearsheet,
    viewer::{Viewer, parse_bind},
};
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::json;

const USAGE: &str = "Usage: glitch-lab compare INPUT [--json]\n\
                     \x20      glitch-lab report INPUT [--format html|markdown] [--json]\n\
                     \x20      glitch-lab serve REGISTRY [--bind IP:PORT] [--code-sha256 HASH] [--comparison INPUT]\n";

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
        [] | ["--help" | "-h"] if !json_output => return Ok(USAGE.to_owned()),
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
    let usage = || PyValueError::new_err(USAGE.trim_end());
    let Some((registry, options)) = args
        .split_first()
        .filter(|(path, _)| !path.starts_with('-'))
    else {
        return Err(usage());
    };
    let mut bind = None;
    let mut code = None;
    let mut comparison = None;
    for option in options.chunks(2) {
        let [key, value] = option else {
            return Err(usage());
        };
        if value.starts_with('-') {
            return Err(usage());
        }
        let slot = match key.as_str() {
            "--bind" => &mut bind,
            "--code-sha256" => &mut code,
            "--comparison" => &mut comparison,
            _ => return Err(usage()),
        };
        if slot.replace(value.as_str()).is_some() {
            return Err(usage());
        }
    }
    let value_error = |error: &dyn std::error::Error| PyValueError::new_err(error.to_string());
    let addr = parse_bind(bind.unwrap_or("127.0.0.1:8080")).map_err(|error| value_error(&error))?;
    let viewer = Viewer::open(Path::new(registry), code, comparison.map(Path::new))
        .map_err(|error| value_error(&error))?;
    let mut interruption = Ok(());
    let served = viewer.serve(addr, || {
        interruption = py.check_signals();
        interruption.is_ok()
    });
    interruption?;
    served.map_err(|error| value_error(&error))?;
    Ok(String::new())
}
