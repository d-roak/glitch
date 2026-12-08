use glitch_engine::pit::{ObservationTime, Stream, visible_indices};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

#[pyfunction]
pub(crate) fn pit_indices(
    times: Vec<(u64, Option<u64>, u64)>,
    decision_ms: u64,
    stream: &str,
    cutoff: u64,
) -> PyResult<Vec<usize>> {
    let stream = match stream {
        "candle" => Stream::Candle,
        "funding" => Stream::Funding {
            next_open_ms: cutoff,
        },
        "book" => Stream::Book { latency_ms: cutoff },
        "trade" => Stream::Trade,
        "static" => Stream::Static,
        _ => return Err(PyValueError::new_err("unknown point-in-time stream")),
    };
    let times: Vec<_> = times
        .into_iter()
        .map(|(source_ms, received_ms, available_ms)| ObservationTime {
            source_ms,
            received_ms,
            available_ms,
        })
        .collect();
    Ok(visible_indices(&times, decision_ms, stream))
}
