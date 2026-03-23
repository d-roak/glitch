# Visualization Crate Overview

`glitch-viz` provides observability for the market data and execution pipeline: Prometheus metrics export, JSONL event persistence, and a real-time TUI execution monitor.

## Architecture

```
broadcast::channel<MarketEvent>
        ↓ (subscribe)
        ├── metrics::record_event()  → Prometheus gauges/counters → :9000/metrics
        ├── sink::start_jsonl_sink() → data_output/{venue}.jsonl
        └── tui::run()               → terminal UI (markets, orders, fills, log, config)
```

All consumers subscribe to the same broadcast channel independently. They run as separate async tasks and don't block each other.

## Visualization Stack

| Tool | Purpose | Workflow |
|------|---------|----------|
| **Jupyter** | Exploratory analysis, backtesting, signal research | `research/` notebooks |
| **Grafana** | Live monitoring of production feeds | Reads Prometheus on `:9000/metrics` |
| **TUI** | Real-time execution monitoring | `just tui` — operator console |

## Modules

| Module | Purpose |
|--------|---------|
| `metrics` | Records market events as Prometheus metrics |
| `signals` | Records strategy signals as Prometheus gauges |
| `sink` | Persists market events as JSONL files (one per venue) |
| `tui` | Real-time terminal UI for execution monitoring and config |

## TUI Module

The TUI (`glitch_viz::tui`) is an execution operator console with 5 tabs:

- **Markets** — live bid/ask/spread/last trade for all subscribed markets
- **Orders** — open orders with side, price, size, fill progress, status
- **Fills** — trade history with lifecycle status (MATCHED → CONFIRMED/FAILED)
- **Log** — execution events, heartbeat status, errors
- **Config** — view settings, open market selector (saves to `config/base.toml`)

All views show human-readable market names and Yes/No outcomes — never raw token IDs.

The TUI accepts two event channels:
- `broadcast::Receiver<MarketEvent>` — market data feed
- `mpsc::UnboundedReceiver<ExecEvent>` — execution events (orders, fills, heartbeat)

## Dependencies

- **glitch-core** — `MarketEvent` type
- **tokio** — async runtime, broadcast channel receiver
- **metrics** / **metrics-exporter-prometheus** — metrics facade and HTTP exporter
- **rust_decimal** — decimal-to-float conversion for metric values
- **serde_json** — JSON serialization for JSONL output
- **ratatui** / **crossterm** — terminal UI rendering
- **tracing** — structured logging

## Usage

Typical setup (from `data/examples/tui.rs`):

```rust
let (tx, _) = broadcast::channel::<MarketEvent>(4096);

// JSONL sink
let rx_sink = tx.subscribe();
glitch_viz::sink::start_jsonl_sink(rx_sink, PathBuf::from("data_output"));

// Prometheus metrics
let mut rx_metrics = tx.subscribe();
tokio::spawn(async move {
    loop {
        match rx_metrics.recv().await {
            Ok(event) => glitch_viz::metrics::record_event(&event),
            Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
});

// TUI
let market_rx = tx.subscribe();
let (_exec_tx, exec_rx) = glitch_viz::tui::dummy_exec_channel();
let (mut terminal, mut state) = glitch_viz::tui::init()?;
glitch_viz::tui::run(&mut terminal, &mut state, market_rx, exec_rx).await?;
glitch_viz::tui::teardown(terminal)?;
```
