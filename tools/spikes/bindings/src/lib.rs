use std::hint::black_box;
use std::panic::catch_unwind;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arrow_array::{Array, Decimal128Array, Int8Array, Int64Array};
use numpy::PyReadonlyArray1;
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::PyAnyMethods;
use pyo3_arrow::{PyArray, PyRecordBatch};

create_exception!(bindings_spike, EngineError, PyException);
create_exception!(bindings_spike, InputError, EngineError);
create_exception!(bindings_spike, InternalError, EngineError);

fn input(code: &'static str) -> PyErr {
    InputError::new_err((code,))
}

fn columns(batch: &PyRecordBatch) -> PyResult<(Int64Array, Int64Array)> {
    let get = |name| {
        batch
            .as_ref()
            .column_by_name(name)
            .and_then(|column| column.as_any().downcast_ref::<Int64Array>())
            .filter(|column| column.null_count() == 0)
            .cloned()
            .ok_or_else(|| input("INVALID_COLUMNS"))
    };
    Ok((get("left")?, get("right")?))
}

#[pyfunction]
fn input_addresses(batch: PyRecordBatch) -> PyResult<(usize, usize)> {
    let (left, right) = columns(&batch)?;
    Ok((
        left.values().as_ptr() as usize,
        right.values().as_ptr() as usize,
    ))
}

fn export<'py, A: Array + 'static>(py: Python<'py>, array: A) -> PyResult<Bound<'py, PyAny>> {
    let array: Arc<dyn Array> = Arc::new(array);
    PyArray::from(array).into_arro3(py)
}

fn simulate(left: &[i64], right: &[i64], signals: &[i8]) -> Result<Int8Array, &'static str> {
    if signals.len() != left.len() {
        return Err("SIGNAL_LENGTH");
    }
    let mut output = Vec::with_capacity(signals.len());
    for ((&left, &right), &signal) in left.iter().zip(right).zip(signals) {
        if !(-1..=1).contains(&signal) {
            return Err("SIGNAL_VALUE");
        }
        // Stub only: sign agreement, with no numerical overflow or financial arithmetic.
        output.push(signal * if left >= right { 1 } else { -1 });
    }
    Ok(Int8Array::from(output))
}

#[pyfunction]
fn vector<'py>(
    py: Python<'py>,
    batch: PyRecordBatch,
    signals: PyArray,
) -> PyResult<(Bound<'py, PyAny>, usize, u64)> {
    let (left, right) = columns(&batch)?;
    let signals = signals
        .array()
        .as_any()
        .downcast_ref::<Int8Array>()
        .filter(|array| array.null_count() == 0)
        .cloned()
        .ok_or_else(|| input("SIGNAL_TYPE"))?;
    let (result, kernel_ns) = py.detach(|| {
        let start = Instant::now();
        let result = simulate(left.values(), right.values(), signals.values());
        (result, start.elapsed().as_nanos() as u64)
    });
    let result = result.map_err(input)?;
    let address = result.values().as_ptr() as usize;
    Ok((export(py, result)?, address, kernel_ns))
}

#[pyfunction]
fn callback<'py>(
    py: Python<'py>,
    batch: PyRecordBatch,
    on_bar: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyAny>, u64)> {
    let (left, right) = columns(&batch)?;
    let started = Instant::now();
    let signals = left
        .values()
        .iter()
        .zip(right.values().iter())
        .map(|(&left, &right)| on_bar.call1(((left, right),))?.extract::<i8>())
        .collect::<PyResult<Vec<_>>>()?;
    let attached_ns = started.elapsed().as_nanos() as u64;
    let output = py
        .detach(|| simulate(left.values(), right.values(), &signals))
        .map_err(input)?;
    Ok((export(py, output)?, attached_ns))
}

#[pyfunction]
fn numpy_address(values: PyReadonlyArray1<'_, f64>) -> PyResult<usize> {
    // Stay attached; a NumPy read-only borrow does not freeze other Python aliases.
    Ok(values.as_slice()?.as_ptr() as usize)
}

#[pyfunction]
fn progress_probe(py: Python<'_>, detached: bool, milliseconds: u64) {
    let work = || {
        let started = Instant::now();
        let mut value = 1u64;
        while started.elapsed() < Duration::from_millis(milliseconds) {
            for _ in 0..1024 {
                value = black_box(value.wrapping_mul(3).wrapping_add(1));
            }
        }
        black_box(value);
    };
    if detached {
        py.detach(work);
    } else {
        work();
    }
}

#[pyfunction]
fn decimal_arrow<'py>(py: Python<'py>, values: PyArray) -> PyResult<(Bound<'py, PyAny>, usize)> {
    let values = values
        .array()
        .as_any()
        .downcast_ref::<Decimal128Array>()
        .filter(|array| array.precision() == 28 && array.scale() == 12 && array.null_count() == 0)
        .ok_or_else(|| input("DECIMAL_TYPE"))?;
    let address = values.values().as_ptr() as usize;
    Ok((export(py, values.clone())?, address))
}

fn canonical(unscaled: i128) -> String {
    let magnitude = unscaled.unsigned_abs();
    let sign = if unscaled < 0 { "-" } else { "" };
    format!(
        "{sign}{}.{:012}",
        magnitude / 1_000_000_000_000,
        magnitude % 1_000_000_000_000
    )
}

fn parse_decimal(text: &str) -> Option<i128> {
    let (whole, fractional) = text.split_once('.')?;
    if fractional.len() != 12 || !fractional.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let coefficient = format!("{whole}{fractional}").parse::<i128>().ok()?;
    (coefficient.unsigned_abs() < 10u128.pow(28) && canonical(coefficient) == text)
        .then_some(coefficient)
}

#[pyfunction]
fn decimal_strings(py: Python<'_>, values: Vec<String>) -> PyResult<Vec<String>> {
    py.detach(|| {
        values
            .iter()
            .map(|text| parse_decimal(text).map(canonical).ok_or("DECIMAL_STRING"))
            .collect::<Result<Vec<_>, _>>()
    })
    .map_err(input)
}

#[inline(never)]
fn panic_kernel(value: u64, trigger: bool) -> u64 {
    assert!(!black_box(trigger), "intentional subprocess probe");
    black_box(value.wrapping_mul(3))
}

#[pyfunction]
fn panic_probe(caught: bool, trigger: bool, rounds: u64) -> PyResult<u64> {
    let mut value = 1u64;
    for _ in 0..rounds {
        value = if caught {
            catch_unwind(|| panic_kernel(value, trigger))
                .map_err(|_| InternalError::new_err(("ENGINE_PANIC",)))?
        } else {
            panic_kernel(value, trigger)
        };
    }
    Ok(value)
}

#[pymodule(gil_used = true)]
fn bindings_spike(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("EngineError", m.py().get_type::<EngineError>())?;
    m.add("InputError", m.py().get_type::<InputError>())?;
    m.add("InternalError", m.py().get_type::<InternalError>())?;
    m.add_function(wrap_pyfunction!(input_addresses, m)?)?;
    m.add_function(wrap_pyfunction!(vector, m)?)?;
    m.add_function(wrap_pyfunction!(callback, m)?)?;
    m.add_function(wrap_pyfunction!(numpy_address, m)?)?;
    m.add_function(wrap_pyfunction!(progress_probe, m)?)?;
    m.add_function(wrap_pyfunction!(decimal_arrow, m)?)?;
    m.add_function(wrap_pyfunction!(decimal_strings, m)?)?;
    m.add_function(wrap_pyfunction!(panic_probe, m)?)?;
    Ok(())
}
