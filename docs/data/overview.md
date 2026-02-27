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
                              JSONL sink     Prometheus       App logic
                             (glitch-viz)    (glitch-viz)
```

## Two Trait Abstractions

CEXs and DEXs have fundamentally different connection models:

| | `Exchange` (CEXs) | `DexConnector` (DEXs) |
|---|---|---|
| **Config** | `ConnectorConfig { symbols }` | `DexConfig { ws_url, chain, pools }` |
| **Connection** | Vendor WebSocket API | RPC WebSocket (Alchemy, Infura, etc.) |
| **Identity** | Symbol pairs (`"btcusdt"`) | Pool addresses + token metadata |
| **Connectors** | Binance, Polymarket | UniswapV3 |

Both traits follow the same pattern:
1. Create the connector struct (zero-sized)
2. Call `start(config, tx)` which spawns an async task
3. The task streams events into the broadcast channel
4. Returns a `JoinHandle` to monitor the task

## Modules

| Module | Purpose |
|--------|---------|
| `exchange` | `Exchange` trait and `ConnectorConfig` for CEX connectors |
| `dex` | `DexConnector` trait, `DexConfig`, `PoolConfig`, `TokenInfo` for DEX connectors |
| `vendors::binance` | Binance combined stream connector |
| `vendors::polymarket` | Polymarket CLOB WebSocket connector |
| `vendors::uniswap` | Uniswap V3 on-chain Swap event subscriber |
| `error` | `DataError` enum for all connector errors |
| `util` | Shared retry/backoff constants and helpers |

## Dependencies

- **glitch-core** — `MarketEvent`, `Venue`, `Symbol`, `Chain`
- **tokio** — async runtime, broadcast channels, task spawning
- **tokio-tungstenite** — WebSocket client (Binance, Polymarket)
- **alloy** — Ethereum RPC client, `sol!` macro, log subscription (Uniswap)
- **rust_decimal** — precise decimal arithmetic for prices/quantities
- **serde/serde_json** — JSON message parsing
- **tracing** — structured logging
