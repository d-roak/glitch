# Roadmap

Phased plan to build out the strategy engine, aggregator, public API, and webapp on top of the existing internal stack. Each phase is sized to be picked up by a focused session or sub-agent — every phase has explicit deliverables, acceptance criteria, and a ready-to-use sub-agent prompt.

This document is meant to be revised as we learn. After completing a phase, update its **Outcome** section and revise downstream phases if needed.

## Phase 0 — Foundations (in progress)

Already underway. Tracked in `.claude/tasks/todo.md` for the Polymarket bot end-to-end verification.

**Deliverables**
- Data connectors: Binance, Polymarket, Uniswap V3 ✓
- Polymarket execution (EIP-712, HMAC, heartbeat, user WS) ✓
- TUI execution console ✓
- Integration bot (`data/examples/bot.rs`) ✓
- Paper-trading broker for live signal validation ✓
- First-pass risk: `LimitChecker`, `PositionMonitor`, `CircuitBreaker` in `glitch-risk` ✓ (see Phase 1 for what's still open)
- Polymarket cron (`accumulate`, `fetch_history`) + Prometheus metrics + systemd units ✓
- Python pytest integration harness (`tests/integration/`) ✓
- CI pipeline (`.github/workflows/ci.yml`) ✓
- `glitch-api` scaffold (axum + utoipa, stub endpoints, OpenAPI emit) ✓
- Webapp scaffold (Next.js 15, Tailwind v4, Phosphor, typed client) ✓ — landing + dashboard wired end-to-end over `/api/glitch/*` proxy

**Acceptance**
- `just ci` green
- Manual end-to-end live order placed and filled on Polymarket
- `just api` + `just webapp` boot; webapp dashboard renders seeded strategies + portfolio from the API
- `pytest tests/integration/` green

---

## Phase 1 — Risk crate ✓ done

**Status:** complete. `glitch-risk` now exposes a unified `RiskService` shared by the bot and `glitch-api`; the future strategy engine will hit the same entry point. See [risk/overview.md](risk/overview.md).

**Shipped**
- `Limits`, `LimitChecker`, `PositionMonitor`, `CircuitBreaker` (Phase 0).
- `RiskEnvelope` + `EnvelopeError` (bounds-checked, serde, round-trips with strategy-graph `risk` field).
- `OrderIntent` / `SizeSpec` / `IntentKind` / `Tif` per [architecture/aggregators.md](architecture/aggregators.md) §"Order path".
- `AccountState` + `StrategyRiskState` (rate window, cooldown bookkeeping).
- `RiskService::check(&OrderIntent, &AccountState) -> Result<(), RiskViolation>`. Order: circuit breaker → account caps → per-strategy envelope (leverage, notional %, concurrent, rate, cooldown).
- `RiskService::validate_envelope(&RiskEnvelope)` static helper used by `POST /v1/strategies`.
- Unified `RiskViolation` enum subsumes the previous per-module errors plus `CircuitBreakerTripped`, `InvalidEnvelope`.
- `RiskAction` + `spawn_risk_monitor(monitor, breaker, interval)` async task that broadcasts `RiskAction::Halt` on breaker trip.
- `RiskSnapshot::capture(&AccountState)` snapshot type for future `GET /v1/risk/snapshot`.
- `data/examples/bot.rs` routes TUI `PlaceOrder` actions through `RiskService::check` before reaching the broker.
- `POST /v1/strategies` validates the strategy graph's `risk` field; missing/bad envelope → 400.
- Unit tests in `risk/src/{envelope,intent,pretrade,reports}.rs` + API tests in `api/src/routes/strategies.rs`.
- Runbook: [runbooks/risk-circuit-breaker.md](runbooks/risk-circuit-breaker.md). Overview: [risk/overview.md](risk/overview.md).

**Follow-ons (deferred, not blocking Phase 2)**
- Per-position drawdown emitting `RiskAction::Reduce` / `Close` (today the monitor only emits `Halt`).
- Persistence of `RiskSnapshot` and a `GET /v1/risk/snapshot` endpoint.
- Removing the broker-embedded `LimitChecker`/`CircuitBreaker` once more brokers exist (kept today as defense-in-depth).

---

## Phase 2 — Aggregator crate

Introduce the `glitch-aggregator` crate per [architecture/aggregators.md](architecture/aggregators.md).

**Deliverables**
- New crate `glitch-aggregator`.
- `AssetRef`, `Universe`, `OrderIntent`, `AggregatedEvent` types (in `glitch-core` or `glitch-aggregator` as appropriate).
- Symbol map loaded from `config/symbols.toml`. Seed entries for BTC / ETH / SOL on Binance and at least one Polymarket BTC market.
- `Aggregator::subscribe(asset)` returns a `broadcast::Receiver<AggregatedEvent>`. Starts the underlying connector lazily.
- `Aggregator::route(intent)` → `Result<OrderResponse, AggregatorError>`. Picks venue, computes venue-specific size and limit, calls the appropriate `Broker`.
- One routing policy: "prefer configured venue, fall back to next".

**Acceptance**
- `cargo test -p glitch-aggregator` green.
- Integration test (with a mocked `Broker`) showing an `OrderIntent { asset: "BTC", side: Buy, size: NotionalUsd(100) }` routes to the configured venue with correct size.
- Manual run: subscribe to `BTC` from `bot.rs` and stream events to the TUI under the asset name, not the Binance symbol.

**Sub-agent prompt**
> Implement `glitch-aggregator` per `docs/architecture/aggregators.md`. Add the crate to the workspace. Define `AssetRef`, `Universe`, `OrderIntent`, `AggregatedEvent`, `RoutingPolicy`, `SymbolMap`. Implement subscription (lazy connector start, re-emit events under user-facing asset names) and `route` (single-venue selection, size unit conversion). Load `config/symbols.toml` via `glitch-io`. Wire into `data/examples/bot.rs` so the TUI shows asset-named events. Add unit tests + a mocked-broker integration test. Do not implement smart cross-venue routing.

---

## Phase 3 — Strategy graph + engine (Rust)

The engine. Sliced across two sessions; **Slices A + B complete**, async live driver remaining.

**Slice A — graph layer ✓ done**
- `glitch-strategy-engine` crate.
- Strategy-graph types (`StrategyGraph`, `Node`, `NodeKind`, `Schedule`, `SizeLiteral`, `DurationLiteral`) with `serde` round-trip against the canonical example fixture.
- `validator::validate` — schema-version range, embedded `RiskEnvelope`, unique ids, reference resolution, type compatibility, at-least-one-action.
- `planner::Plan` — topological sort, cycle detection, deduped `SourceKey` set for aggregator subscription.
- `Engine::load(StrategyGraph)` → validated `StrategyHandle { graph, plan }`.

**Slice B — runtime layer ✓ done**
- `indicators::IndicatorEvaluator` — curated library (`sma`, `ema`, `rolling_max`, `rolling_min`, `pct_change`, `pct_change_from`, `zscore`). Time-windowed indicators evict lazily; EMA uses time-decay `alpha = 1 - exp(-dt/tau)`.
- `conditions::ConditionEvaluator` — `lt`, `gt`, `between`, `crosses_above`, `crosses_below`, `crossover`, `and`, `or`, `not`; crossing variants carry per-condition previous-tick memory.
- `runtime::Interpreter::on_event(&AggregatedEvent)` — synchronous, deterministic graph evaluation. Returns `FiredAction { node_id, action, intent }` for every action whose trigger transitions `Some(false) → Some(true)` on the tick.
- Action translation: `open_position` and `place_order` produce complete `OrderIntent`s (size literal → `SizeSpec`, last-known price stamped as `intent.limit`). The remaining action variants emit `FiredAction { intent: None }` pending a position store (tracked as a follow-on).
- Fixtures-driven integration test: `engine/tests/btc_drawdown_run.rs` drives a synthetic price tape through `tests/fixtures/btc_drawdown.json` and asserts the action trace fires once at the breach, re-arms after recovery, and ignores unrelated assets.

**Acceptance — Slices A + B**
- ✓ `tests/fixtures/btc_drawdown.json` round-trips through the engine and produces the expected action trace.
- ✓ `cargo test -p glitch-strategy-engine` — 43 unit + 6 integration tests green.
- ✓ `just test` — 229 / 229 workspace tests green.

**Remaining in Phase 3 (follow-on session)**
- Async live driver: subscribe via `Aggregator::subscribe`, multiplex per-asset receivers, call `Interpreter::on_event` per event, run `RiskService::check` + `Aggregator::route` on each emitted intent, resolve `SizeSpec::PctPortfolio` → `BaseQty` before routing. Wire into `data/examples/bot.rs`.
- Translate `close_position`, `cancel_all`, `set_stop`, `set_take_profit` once a position store exists (likely with Phase 6).
- Backtest `replay()` harness is intentionally deferred — Phase 5.

---

## Phase 4 — Public API (`glitch-api`)

REST + WebSocket gateway that the webapp talks to. Same process as `engine-host` initially.

**Status:** scaffold landed in Phase 0 (axum + utoipa, stub endpoints, OpenAPI emit, in-memory state). Remaining work in this phase is real engine bindings and the rest of the v1 surface.

**Deliverables**
- New crate `glitch-api` using `axum`. ✓
- Endpoints per [architecture/webapp.md](architecture/webapp.md#api-contract). (partial: strategies CRUD-lite, portfolio + WS, venues, health)
- OpenAPI spec emitted at build time; checked into `docs/api/openapi.yaml`. ✓
- Auth: session cookie + bearer-token middleware (placeholder provider; real OAuth in Phase 7).
- Engine handle injected so the API can submit graph-based strategies and stream live state.
- WebSocket streams for runs and portfolio. (portfolio WS shipped; runs stream pending engine)

**Acceptance**
- `curl -X POST /v1/strategies` with the BTC drawdown strategy graph returns 200 and the strategy id.
- `wscat -c /v1/streams/runs/{id}` streams trade events end-to-end.
- OpenAPI lints clean.

**Sub-agent prompt**
> Implement `glitch-api` per `docs/architecture/webapp.md` API contract. Use `axum`. Inject `EngineHandle`, `AggregatorHandle`, `RiskHandle`. Emit `docs/api/openapi.yaml` at build (use `utoipa` or `aide`). Implement all v1 endpoints with stubbed-but-correct response shapes; live state streaming via WebSocket. Add an integration test that submits the BTC drawdown strategy graph and asserts a strategy id is returned. Auth is a placeholder header for now — leave a clear TODO for Phase 7.

---

## Phase 5 — Historical data + backtesting

Replay historical data through the interpreter so backtests share code with live runs.

**Deliverables**
- Historical store: parquet or DuckDB files of normalized `MarketEvent`s per venue/asset/day. Loader hides the storage detail behind a stream API.
- Backtest harness in `glitch-strategy-engine` that drives the interpreter from a historical stream and records orders, fills (via a simulator), and P&L.
- A simple fill simulator (`execution/simulators/`) for limit fills against bid/ask history.
- Backtest results persisted under `data_output/backtests/{run_id}/`.

**Acceptance**
- Run a backtest of the BTC drawdown strategy graph over 30 days of recorded Binance data; results are deterministic across runs.
- The simulator produces realistic-looking trades (no time-travel fills).

**Sub-agent prompt**
> Implement the backtest harness in `glitch-strategy-engine`. Add a historical-stream interface and a parquet loader. Implement a basic fill simulator in `execution/simulators/`. Persist run artifacts to `data_output/backtests/{run_id}/`. Add an integration test that backtests the BTC drawdown strategy graph against a small fixture parquet file and asserts a stable equity curve hash. Document data layout in `docs/data/historical.md`.

---

## Phase 6 — Persistence

In-memory state moves to Postgres. Required before public users hit the API.

**Deliverables**
- Postgres schema for: users, venue accounts, strategies, strategy versions, runs, fills, audit logs.
- `glitch-store` crate (sqlx) wrapping the schema with typed queries.
- Migrations under `infra/migrations/`.
- API + engine read/write through `glitch-store`.

**Acceptance**
- Restart `engine-host` mid-run; live runs resume cleanly.
- All v1 API endpoints exercise the store.

**Sub-agent prompt**
> Add a `glitch-store` crate using `sqlx` + Postgres. Define schemas for users, venue accounts, strategies, strategy versions, runs, fills, audit logs. Generate migrations into `infra/migrations/`. Replace the in-memory state in `glitch-api`, `glitch-risk`, and `glitch-strategy-engine` with `glitch-store` calls. Add a docker-compose Postgres for dev. Document in `docs/runbooks/persistence.md`.

---

## Phase 7 — Webapp foundations

Set up the webapp shell and ship the static surfaces (landing, dashboard, settings) plus venue connection flows.

**Status:** scaffold landed in Phase 0 (Next.js 15, Tailwind v4, Phosphor, generated typed client, landing + dashboard, live portfolio WS). Remaining work is auth, settings, the venue-connect flow, and an e2e test.

**Deliverables**
- `webapp/` Next.js workspace (TS, Tailwind, Phosphor). ✓
- Auth (NextAuth or our own) wired against `glitch-api`.
- Pages: landing ✓, dashboard ✓, settings, venues. Strategy authoring is a stub.
- OpenAPI client generated from `docs/api/openapi.yaml`. ✓
- Realtime portfolio stream rendered on the dashboard. ✓

**Acceptance**
- A user can sign in, connect a venue (API key form for CEX, wallet-connect placeholder for DEX), and see their portfolio.

**Sub-agent prompt**
> Bootstrap `webapp/` per `docs/architecture/webapp.md` (Next.js App Router, TS, Tailwind, Phosphor icons). Generate the API client from `docs/api/openapi.yaml`. Implement auth, dashboard, settings, and venue-connection pages. Stream portfolio updates over WebSocket. Strategy authoring pages render a "coming soon" placeholder. Do NOT add a strategies editor in this phase. Add a basic e2e test with Playwright covering sign-in and venue connection.

---

## Phase 8 — Blocks editor

The no-code authoring surface.

**Deliverables**
- React Flow canvas with typed nodes matching the strategy graph.
- Palette + inspector panels.
- Live strategy-graph JSON preview + graph import.
- Local schema validation against the strategy-graph JSON schema.
- "Publish" flow that POSTs to `glitch-api`.

**Acceptance**
- A user can build the BTC drawdown strategy entirely in the editor and publish it.
- Loading the published graph back into the editor reproduces the canvas exactly.

**Sub-agent prompt**
> Implement the blocks editor in `webapp/` per `docs/architecture/webapp.md`. Use React Flow. Render every node kind defined in `docs/architecture/strategy-graph.md` with a custom node component and an inspector form. Validate edges by type. Show a live strategy-graph JSON pane. Allow graph import. Publish via `POST /v1/strategies`. Add a Playwright test that builds the BTC drawdown strategy by simulating clicks and asserts the published graph matches the canonical fixture.

---

## Phase 9 — Python authoring + sandbox

Both SDK mode (in-browser via Pyodide) and procedural sandbox (engine-side).

**Deliverables**
- `glitch_sdk` Python package (declarative). Built and published to PyPI (or hosted internally for now).
- Monaco editor in the webapp with Glitch SDK typings.
- In-browser Pyodide runner that executes the script and serializes the strategy graph.
- Engine-side sandbox: process-isolated Python worker, narrow bridge protocol mirroring the strategy-graph action set.
- Resource caps (CPU, memory, queue depth).

**Acceptance**
- SDK mode: a user pastes the BTC drawdown script, publishes, and gets the same strategy graph as the blocks editor produced.
- Procedural mode: a procedural variant runs in the sandbox; CPU cap kills a malicious infinite loop within 1s.

**Sub-agent prompt**
> Implement Python authoring per `docs/architecture/strategy-graph.md#authoring-surfaces` and `docs/architecture/webapp.md#authoring-modes`. Build the `glitch_sdk` Python package (declarative; emits a strategy graph; round-trip-tested against the BTC drawdown fixture). Add a Pyodide-based editor view in the webapp. Add an engine-side sandbox worker in `glitch-strategy-engine/python` with a process-isolated worker, bridge protocol, and resource caps. Add tests for the bridge and a sandbox-escape resistance test.

---

## Phase 10 — Backtest UI + live run UI

Wire the run experience end-to-end in the webapp.

**Deliverables**
- Run detail page with equity curve, trade table, graph hot-spot overlay.
- Live run page with positions, orders, fills, risk gauges, log, kill switch.
- Backtest launcher.

**Acceptance**
- A user can launch a backtest from the editor and see the run results.
- A user can deploy live, watch a fill come in, and stop the strategy.

**Sub-agent prompt**
> Implement the run UI in `webapp/`. Render equity curves with `lightweight-charts` or `recharts`. Stream live state over WebSocket. Show the strategy graph with hot-spot highlighting (which conditions fired, frequency). Implement the kill-switch flow. Add Playwright tests for the backtest launch flow and the live-run kill switch.

---

## Phase 11 — Hardening

Production readiness once the loop is closed.

**Deliverables**
- Rate limits + abuse protection on `glitch-api`.
- Audit log review surface in `webapp/`.
- Sentry + PostHog wired up.
- Disaster recovery runbooks (`docs/runbooks/`).
- Load testing (`k6` or similar) on the API and WS endpoints.

**Acceptance**
- API survives a 10× sustained load test without dropping live runs.
- DR runbook walked through end-to-end on staging.

---

## Cross-cutting practices

- **Plan before writing.** For any phase, the sub-agent should produce a plan and confirm it before implementation, per `~/.claude/CLAUDE.md`.
- **Update docs as you go.** Architecture docs are the source of truth — if implementation diverges, update the doc in the same PR.
- **Tests near the source.** Unit tests in `#[cfg(test)]` modules; cross-system in `tests/`.
- **No public references to `strategies/` or `research/`.** Examples and docs use generic strategy descriptions only.
- **Conventional commits.** No Claude attribution. Single-line subjects.
