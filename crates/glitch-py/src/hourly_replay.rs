//! Offline bridge from completed-bar directions to native paper accounting.

use glitch_engine::hourly_paper::{Bar, Config, ENGINE_ID, Funding, simulate};
use glitch_num::Dec;
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::json;

type BarRow = (u64, String, String, String, String);

#[pyfunction]
#[pyo3(signature = (bars, funding, signals, *, initial_cash, exposure, min_notional, size_decimals, fee_bps, slippage_bps, credit_funding))]
#[expect(
    clippy::too_many_arguments,
    reason = "each replay assumption is an explicit keyword"
)]
pub(crate) fn replay_hourly(
    py: Python<'_>,
    bars: Vec<BarRow>,
    funding: Vec<(u64, String)>,
    signals: Vec<i8>,
    initial_cash: &str,
    exposure: &str,
    min_notional: &str,
    size_decimals: u8,
    fee_bps: &str,
    slippage_bps: &str,
    credit_funding: bool,
) -> PyResult<String> {
    let bars = bars
        .into_iter()
        .map(|(start_ms, open, high, low, close)| {
            Ok(Bar {
                start_ms,
                open: decimal(&open)?,
                high: decimal(&high)?,
                low: decimal(&low)?,
                close: decimal(&close)?,
            })
        })
        .collect::<PyResult<Vec<_>>>()?;
    let funding = funding
        .into_iter()
        .map(|(time_ms, rate)| {
            Ok(Funding {
                time_ms,
                rate: decimal(&rate)?,
            })
        })
        .collect::<PyResult<Vec<_>>>()?;
    let config = Config {
        initial_cash: decimal(initial_cash)?,
        exposure: decimal(exposure)?,
        min_notional: decimal(min_notional)?,
        size_decimals,
        fee_bps: decimal(fee_bps)?,
        slippage_bps: decimal(slippage_bps)?,
        credit_funding,
    };
    let replay = py
        .detach(move || simulate(&bars, &funding, &signals, config))
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    let fills: Vec<_> = replay
        .fills
        .iter()
        .map(|fill| {
            json!({
                "time_ms": fill.time_ms,
                "direction": fill.direction,
                "quantity": fill.quantity.to_canonical_string(),
                "price": fill.price.to_canonical_string(),
                "fee": fill.fee.to_canonical_string(),
                "reduce_only": fill.reduce_only,
            })
        })
        .collect();
    Ok(json!({
        "engine_id": ENGINE_ID,
        "live_eligible": false,
        "equity": replay.equity.iter().map(Dec::to_canonical_string).collect::<Vec<_>>(),
        "fills": fills,
        "funding_paid": replay.funding_paid.to_canonical_string(),
        "skipped_entries": replay.skipped_entries,
    })
    .to_string())
}

fn decimal(text: &str) -> PyResult<Dec> {
    Dec::parse(text).map_err(|error| PyValueError::new_err(format!("invalid decimal: {error}")))
}
