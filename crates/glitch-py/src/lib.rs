mod binary_scenarios;
mod lab;

use pyo3::prelude::*;
use pyo3::wrap_pyfunction;

#[pyfunction]
fn ping() -> &'static str {
    "pong"
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(ping, module)?)?;
    module.add_function(wrap_pyfunction!(lab::lab_main, module)?)?;
    Ok(())
}
