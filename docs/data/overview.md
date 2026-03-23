# Data Crate Overview

`glitch-data` provides real-time market data connectors for centralized exchanges (CEXs), decentralized exchanges (DEXs), and prediction markets. All connectors emit a unified `MarketEvent` stream via `tokio::sync::broadcast`.

## Architecture

```
External Sources
├── Binance (WebSocket)        ── Exchange trait ──┐
├── Polymarket (WebSocket)     ── Exchange trait ──┤
└── Uniswap V3 (RPC WS)       ── DexConnector ────┤
                                                   ↓
                                    broadcast::channel<MarketEvent>
                                                   ↓
                                    ┌──────────────┼──────────────┐
                                    ↓              ↓              ↓
                              JSONL sink     Prometheus        TUI / App
                             (glitch-viz)    (glitch-viz)    (glitch-viz)
```

## Two Trait Abstractions

CEXs and DEXs have fundamentally different connection models:

| | `Exchange` (CEXs) | `DexConnector` (DEXs) |
|---|---|---|
| **Config** | `ConnectorConfig { symbols }` | `DexConfig { ws_url, chain, pools }` |
| **Connection** | Vendor WebSocket API | RPC WebSocket (Alchemy, Infura, etc.) |
| **Identity** | Symbol pairs (`"btcusdt"`) or token IDs | Pool addresses + token metadata |
| **Connectors** | Binance, Polymarket | UniswapV3 |

Both traits follow the same pattern:
1. Create the connector struct (zero-sized)
2. Call `start(config, tx)` which spawns an async task
3. The task streams events into the broadcast channel
4. Returns a `JoinHandle` to monitor the task

## Crate Structure

Each connector is an independent crate, usable standalone without pulling in unrelated dependencies:

```
data/
├── core/             glitch-data-core       (traits, errors, retry utils)
├── binance/          glitch-data-binance    (Binance combined stream)
├── polymarket/       glitch-data-polymarket (Polymarket WS + REST + types)
├── uniswap/          glitch-data-uniswap   (Uniswap V3 Swap events)
├── Cargo.toml        glitch-data            (umbrella re-export crate)
├── src/lib.rs
└── examples/
    ├── feed.rs       Config-driven Polymarket feed (stdout)
    └── tui.rs        TUI execution monitor with market selector
```

| Crate | Purpose | Key deps |
|-------|---------|----------|
| `glitch-data-core` | `Exchange`/`DexConnector` traits, `DataError`, retry utils | glitch-core, tokio, thiserror |
| `glitch-data-binance` | Binance combined stream connector | glitch-data-core, tokio-tungstenite |
| `glitch-data-polymarket` | Polymarket WS feed, Gamma API, CLOB reader | glitch-data-core, tokio-tungstenite, reqwest |
| `glitch-data-uniswap` | Uniswap V3 on-chain Swap event subscriber | glitch-data-core, alloy |
| `glitch-data` | Umbrella crate that re-exports all of the above | all sub-crates |

## Dependencies

- **glitch-core** — `MarketEvent`, `Venue`, `Symbol`, `Chain`
- **glitch-data-core** — shared traits and error types for all connectors
- **tokio** — async runtime, broadcast channels, task spawning
- **tokio-tungstenite** — WebSocket client (Binance, Polymarket)
- **reqwest** — HTTP client for REST APIs (Polymarket Gamma/CLOB)
- **alloy** — Ethereum RPC client, `sol!` macro, log subscription (Uniswap only)
- **rust_decimal** — precise decimal arithmetic for prices/quantities
- **serde/serde_json** — JSON message parsing
- **tracing** — structured logging
