use std::{collections::BTreeMap, path::Path};

use glitch_lab::{Cell, DatasetCatalog, DatasetFiles, Outcome, declare_study, run_study};
use glitch_store::{Registry, Table};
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
    let mut catalog = DatasetCatalog::default();
    for cell in &cells {
        let id = cell.dataset.id();
        if let Some((data, provenance)) = files.get(id)
            && catalog.get(id).is_none()
        {
            catalog
                .register(cell.dataset.clone(), data, provenance)
                .map_err(value_error)?;
        }
    }
    let registry = Registry::open_rw(Path::new(registry_path)).map_err(value_error)?;
    if !registry
        .records(Table::Runs)
        .map_err(value_error)?
        .is_empty()
    {
        return Err(value_error("expected a fresh study registry"));
    }
    let id =
        declare_study(&registry, declared_at_ms, evaluator_sha256, &cells).map_err(value_error)?;
    run_study(&registry, id, evaluator_sha256, &catalog, &files, |input| {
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
    })
    .map_err(value_error)?;
    Ok(registry
        .records(Table::RunEvents)
        .map_err(value_error)?
        .into_iter()
        .map(|record| record.payload_json)
        .collect())
}

fn value_error(error: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(error.to_string())
}
