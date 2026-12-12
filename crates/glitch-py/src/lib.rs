mod binary_scenarios;
mod causality;
mod hourly_replay;
mod lab;
mod pit;
mod study;

use pyo3::prelude::*;
use pyo3::wrap_pyfunction;

#[pyfunction]
fn ping() -> &'static str {
    "pong"
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(ping, module)?)?;
    module.add_function(wrap_pyfunction!(causality::causal_difference, module)?)?;
    module.add_function(wrap_pyfunction!(pit::pit_indices, module)?)?;
    module.add_function(wrap_pyfunction!(lab::lab_main, module)?)?;
    module.add_function(wrap_pyfunction!(study::freeze_study, module)?)?;
    module.add_function(wrap_pyfunction!(study::plan_validation, module)?)?;
    module.add_function(wrap_pyfunction!(study::run_offline_study, module)?)?;
    module.add_function(wrap_pyfunction!(study::run_guard_study, module)?)?;
    module.add_function(wrap_pyfunction!(study::start_proxy_archive, module)?)?;
    module.add_function(wrap_pyfunction!(study::finish_proxy_archive, module)?)?;
    module.add_function(wrap_pyfunction!(hourly_replay::replay_hourly, module)?)?;
    Ok(())
}
