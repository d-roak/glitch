# Visualization Crate Overview

`glitch-viz` provides observability for the market data pipeline: Prometheus metrics export and JSONL event persistence.

## Architecture

```
broadcast::channel<MarketEvent>
        ↓ (subscribe)
        ├── metrics::record_event()  → Prometheus gauges/counters → :9000/metrics
        └── sink::start_jsonl_sink() → data_output/{venue}.jsonl
```

Both consumers subscribe to the same broadcast channel independently. They run as separate async tasks and don't block each other.

## Modules

| Module | Purpose |
|--------|---------|
| `metrics` | Records market events as Prometheus metrics |
| `sink` | Persists market events as JSONL files (one per venue) |

## Dependencies

- **glitch-core** — `MarketEvent` type
- **tokio** — async runtime, broadcast channel receiver
- **metrics** / **metrics-exporter-prometheus** — metrics facade and HTTP exporter
- **rust_decimal** — decimal-to-float conversion for metric values
- **serde_json** — JSON serialization for JSONL output
- **tracing** — structured logging

## Usage

Both modules are designed as fire-and-forget consumers. Typical setup (from `data/examples/feed.rs`):

```rust
let (tx, _) = broadcast::channel::<MarketEvent>(4096);

// JSONL sink
let rx_sink = tx.subscribe();
let sink_handle = glitch_viz::sink::start_jsonl_sink(rx_sink, PathBuf::from("data_output"));

// Prometheus metrics
let mut rx_metrics = tx.subscribe();
let metrics_handle = tokio::spawn(async move {
    loop {
        match rx_metrics.recv().await {
            Ok(event) => glitch_viz::metrics::record_event(&event),
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!(skipped = n, "metrics consumer lagged");
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
});
```

The Prometheus exporter must be installed separately (typically at startup):

```rust
metrics_exporter_prometheus::PrometheusBuilder::new()
    .with_http_listener(([0, 0, 0, 0], 9000))
    .install()
    .expect("failed to start Prometheus exporter");
```
