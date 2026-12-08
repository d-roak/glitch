use pyo3::{exceptions::PyValueError, prelude::*};

/// Run whole-series Python evaluators while keeping cutoff and output alignment in the host.
#[pyfunction]
pub(crate) fn causal_difference(
    decisions: Vec<u64>,
    probes: Vec<usize>,
    evaluate: &Bound<'_, PyAny>,
) -> PyResult<Option<(u64, usize)>> {
    if decisions.len() < 2
        || decisions
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if left >= right))
        || probes.is_empty()
    {
        return Err(PyValueError::new_err(
            "invalid causality decisions or probes",
        ));
    }
    let baseline: Vec<Py<PyAny>> = evaluate.call0()?.extract()?;
    if baseline.len() != decisions.len() {
        return Err(PyValueError::new_err(
            "causality output must align with decisions",
        ));
    }
    for probe in probes {
        let &cutoff = decisions
            .get(probe)
            .ok_or_else(|| PyValueError::new_err("causality probe is outside the fixture"))?;
        let changed: Vec<Py<PyAny>> = evaluate.call1((cutoff, false))?.extract()?;
        let prefix: Vec<Py<PyAny>> = evaluate.call1((cutoff, true))?.extract()?;
        if changed.len() != baseline.len() || prefix.len() != probe + 1 {
            return Err(PyValueError::new_err(
                "causality output must align with decisions",
            ));
        }
        let py = evaluate.py();
        for (index, ((original, changed), prefix)) in
            baseline.iter().zip(&changed).zip(&prefix).enumerate()
        {
            if !original.bind(py).eq(changed.bind(py))? || !original.bind(py).eq(prefix.bind(py))? {
                return Ok(Some((cutoff, index)));
            }
        }
    }
    Ok(None)
}
