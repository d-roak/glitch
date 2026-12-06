use std::{collections::BTreeMap, path::Path};

use glitch_lab::{Cell, DatasetFiles, Outcome, run_new_study};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use serde_json::Value;

#[pyfunction]
pub(crate) fn freeze_study(toml: &str) -> PyResult<(String, String)> {
    let study = glitch_lab::study::StudyDeclaration::from_toml(toml).map_err(value_error)?;
    Ok((study.canonical_json().into(), study.sha256().into()))
}

#[pyfunction]
pub(crate) fn run_offline_study(
    registry_path: &str,
    cells_json: &str,
    files: BTreeMap<String, DatasetFiles>,
    evaluator_sha256: &str,
    declared_at_ms: i64,
    evaluate: &Bound<'_, PyAny>,
) -> PyResult<Vec<String>> {
    let cells: Vec<Cell> = serde_json::from_str(cells_json).map_err(value_error)?;
    run_new_study(
        Path::new(registry_path),
        declared_at_ms,
        evaluator_sha256,
        &cells,
        &files,
        |input| {
            let result = evaluate
                .call1((
                    input.cell.id.as_str(),
                    PyBytes::new(evaluate.py(), input.data),
                    input.seed,
                ))
                .and_then(|output| output.extract::<String>())
                .and_then(|json| {
                    serde_json::from_str::<BTreeMap<String, Value>>(&json).map_err(value_error)
                });
            match result {
                Ok(metrics) => Outcome::Completed { metrics },
                Err(error) => Outcome::Untestable {
                    reason: error.to_string(),
                },
            }
        },
    )
    .map_err(value_error)
}

fn value_error(error: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(error.to_string())
}
