use metrics::gauge;

/// Record a strategy signal as a Prometheus gauge.
pub fn record_signal(strategy: &str, signal_name: &str, symbol: &str, value: f64) {
    gauge!(
        "strategy_signal",
        "strategy" => strategy.to_string(),
        "signal" => signal_name.to_string(),
        "symbol" => symbol.to_string()
    )
    .set(value);
}
