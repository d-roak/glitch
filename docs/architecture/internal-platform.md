# Internal Platform

The Rust monorepo that the internal quant team uses directly, and that the public webapp sits on top of. This document describes the current state and the gaps to close.

## Current state

### Workspace layout

```
glitch/
├── libs/
│   ├── core/         glitch-core      shared types (Side, Venue, Symbol, MarketEvent, …)
│   ├── utils/        glitch-utils     misc helpers
│   ├── math/         glitch-math      math helpers
│   └── io/           glitch-io        config loading (TOML), env helpers
├── data/
│   ├── core/         glitch-data-core      Exchange / DexConnector traits, retry utils
│   ├── binance/      glitch-data-binance   combined WS stream
│   ├── polymarket/   glitch-data-polymarket WS + Gamma + CLOB reader
│   ├── uniswap/      glitch-data-uniswap   V3 swap subscription via alloy
│   └── src/lib.rs    glitch-data            umbrella re-exports
├── execution/
│   ├── src/lib.rs    glitch-execution         Broker trait, OrderRequest/Response/OpenOrder
│   └── polymarket/   glitch-execution-polymarket Polymarket CLOB broker (HMAC L2 + EIP-712)
├── risk/             glitch-risk      limits, monitors, circuit breaker (Rust) + Python PnL tracker
├── visualization/    glitch-viz       metrics, JSONL sink, TUI
├── strategies/       (private submodule)  strategies/_template + concrete strategies
├── research/         (private submodule)  notebooks
├── config/           base / dev / prod TOML
├── infra/            Docker, scripts
└── docs/
```

### Implemented

- **Data feeds:** Binance, Polymarket, Uniswap V3 — each as an independent crate with retry/backoff, emitting a unified `MarketEvent` over a broadcast channel.
- **Polymarket execution:** EIP-712 order signing, L2 HMAC auth, heartbeat loop, authenticated user WebSocket. End-to-end order placement, fills, cancels.
- **Observability:** Prometheus metrics on `:9000/metrics`, JSONL sink under `data_output/`, ratatui TUI with markets/orders/fills/log/config tabs.
- **Strategy template:** `Strategy` and `OrderStrategy` traits with `Signal` / `OrderSignal` types in `strategies/_template`.
- **Integration bot:** `data/examples/bot.rs` wires data + execution + strategy + TUI for live Polymarket runs.
- **Paper trading:** in-process paper broker for live signal validation without real orders. Outputs in `data/paper_trades/`.
- **Risk:** `glitch-risk` exposes the unified `RiskService::check(&OrderIntent, &AccountState)` shared by the bot and `glitch-api`. Covers account-wide caps (notional, open positions, daily loss via `LimitChecker`), per-strategy envelope (leverage, notional %, concurrent, order-rate, cooldown via `RiskEnvelope`), and circuit-breaker state. `spawn_risk_monitor` broadcasts `RiskAction` events; `RiskSnapshot::capture` is the snapshot type the API will serve. Python `pnl_tracker.py` covers the integration harness. See [../risk/overview.md](../risk/overview.md) and [../runbooks/risk-circuit-breaker.md](../runbooks/risk-circuit-breaker.md).
- **Polymarket cron:** scheduled `accumulate` and `fetch_history` binaries with Prometheus metrics; systemd units in `infra/systemd/`. See [../grafana-polymarket-cron.md](../grafana-polymarket-cron.md).
- **Integration test harness:** Python pytest pipeline (`tests/integration/`) wires `MockDataSource → SignalEngine → PaperBroker → (LimitChecker + PnLTracker)`. Network-free.
- **CI:** GitHub Actions at `.github/workflows/ci.yml`.
- **Config:** TOML-driven (`config/base.toml`); credentials via env vars.
- **Public API scaffold** (`glitch-api`, `api/`) — axum + utoipa. Stub endpoints for strategies, portfolio (REST + WS), venues, health. In-memory state. OpenAPI emitted to `docs/api/openapi.yaml` via `just openapi`.
- **Webapp scaffold** (`webapp/`) — Next.js 15 (App Router) + Tailwind v4 + Phosphor. Landing page, dashboard reading strategies/portfolio/venues from the API, live portfolio WebSocket. Typed client generated from the OpenAPI spec.

### Not implemented (the gaps)

- **Aggregator layer** (`glitch-aggregator`) — user-facing asset names, venue selection, order routing. See [aggregators.md](aggregators.md).
- **Strategy engine** (`glitch-strategy-engine`) — strategy-graph types, validator, planner, interpreter, Python bridge. See [strategy-graph.md](strategy-graph.md).
- **Risk follow-ons** — per-position drawdown emitting `RiskAction::Reduce`/`Close` (today only `Halt` is emitted), persistence of `RiskSnapshot`, and a `GET /v1/risk/snapshot` endpoint to surface it.
- **`glitch-api`: real engine bindings.** Today's API is stubs over in-memory state. Once the engine + aggregator + risk land, swap the in-memory store for engine/aggregator/risk handles.
- **Webapp: authoring surfaces.** Landing + dashboard exist; the blocks editor, Python authoring, run UI, auth, and venue-connect flows are not built. See [webapp.md](webapp.md).
- **Additional venues** — at minimum: a CEX perp connector (Binance USDM futures or Hyperliquid) for the leveraged-trading use cases.
- **Backtesting harness** — historical replay over the same interpreter used live.
- **Persistence** — strategies, runs, fills, and audit logs need a durable store (Postgres).

## Engine-host process

The target deployment shape is a single `engine-host` Rust binary that runs:

- All connector crates that the active strategies need (lazily started).
- The aggregator.
- The strategy engine + Python worker pool.
- The risk service.
- The observability exporters.

`engine-host` is the only process with venue credentials and direct venue connectivity. `glitch-api` and Python sandboxes talk to it over local IPC (gRPC over Unix socket is the current best guess). See [overview.md](overview.md#process-topology-target).

Internally, `engine-host` is also used directly from the integration bot and TUI — those bind in-process rather than over IPC.

## Internal vs. public strategies

- **Internal Rust strategies** live in `strategies/` (private submodule). They implement the `Strategy` / `OrderStrategy` traits and run in-process. This path stays for advanced research and latency-sensitive logic that doesn't fit the strategy graph.
- **Public graph-based strategies** run through the engine's strategy-graph interpreter and risk envelope, regardless of which surface (no-code, Python SDK, procedural Python) authored them.

The aggregator and risk crates are shared between the two paths.

## Operational expectations

- Pre-merge: `just ci` (fmt-check + clippy `-D warnings` + tests) green.
- Live runs: heartbeat green, Prometheus reachable, JSONL sink writing, no risk-violation events in the last hour.
- Secrets: never committed. `.env.example` enumerates required vars; production uses a vault.

## Where to read next

- [overview.md](overview.md) — system-level architecture.
- [strategy-graph.md](strategy-graph.md) — the strategy graph the new strategy engine consumes.
- [aggregators.md](aggregators.md) — venue normalization.
- [webapp.md](webapp.md) — public surface.
- [../roadmap.md](../roadmap.md) — phased plan.
