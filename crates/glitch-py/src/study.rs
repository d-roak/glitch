use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use glitch_lab::{Cell, DatasetFiles, LabelInterval, Outcome, run_new_study};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use serde_json::Value;

#[pyfunction]
pub(crate) fn freeze_study(toml: &str) -> PyResult<(String, String)> {
    let study = glitch_lab::study::StudyDeclaration::from_toml(toml).map_err(value_error)?;
    Ok((study.canonical_json().into(), study.sha256().into()))
}

#[pyfunction]
pub(crate) fn plan_validation(
    declaration_json: &[u8],
    intervals_ms: Vec<(u64, u64)>,
) -> PyResult<(String, String)> {
    let study =
        glitch_lab::study::StudyDeclaration::from_json(declaration_json).map_err(value_error)?;
    let labels: Vec<_> = intervals_ms
        .into_iter()
        .map(|(start_ms, end_ms)| LabelInterval { start_ms, end_ms })
        .collect();
    let plan = study.validation_plan(&labels).map_err(value_error)?;
    Ok((
        study.sha256().into(),
        serde_json::to_string(&plan).map_err(value_error)?,
    ))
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

#[pyfunction]
pub(crate) fn start_proxy_archive(run: PathBuf, declaration: &[u8]) -> PyResult<()> {
    glitch_lab::proxy_archive::start(&run, declaration)?;
    Ok(())
}

#[pyfunction]
pub(crate) fn finish_proxy_archive(run: PathBuf, result: &[u8]) -> PyResult<()> {
    glitch_lab::proxy_archive::finish(&run, result)?;
    Ok(())
}

#[pyfunction]
pub(crate) fn run_guard_study(
    registry_path: &str,
    declared_at_ms: i64,
    declaration_json: &[u8],
    inputs: BTreeMap<String, Vec<u8>>,
    score_gain: &Bound<'_, PyAny>,
) -> PyResult<String> {
    let report = glitch_lab::guards::run_guard_study(
        Path::new(registry_path),
        declared_at_ms,
        declaration_json,
        &inputs,
        |id, data, order| {
            score_gain
                .call1((id, PyBytes::new(score_gain.py(), data), order.to_vec()))
                .and_then(|gain| gain.extract::<Option<i64>>())
                .ok()
                .flatten()
        },
    )
    .map_err(value_error)?;
    serde_json::to_string(&report).map_err(value_error)
}
