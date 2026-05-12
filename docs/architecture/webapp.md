# Public Webapp

A hosted TypeScript app that lets external users build, backtest, and run trading strategies on top of the Glitch engine. Two authoring modes, one canonical representation: the strategy graph.

## Tech stack

- **Framework:** Next.js (App Router) + React + TypeScript.
- **Styling:** Tailwind + Phosphor icons (per project preference — never Lucide/Heroicons).
- **State / data:** TanStack Query for server state, Zustand for editor state.
- **Graph editor:** React Flow (typed nodes + edges). Custom node renderers per node kind.
- **Code editor (Python):** Monaco with a custom Glitch SDK language server (autocomplete on `glitch_sdk` symbols, type errors).
- **API client:** generated from an OpenAPI spec emitted by `glitch-api`.
- **Realtime:** WebSocket connection to `glitch-api` for live state (orders, fills, P&L, logs).
- **Auth:** OAuth (Google/GitHub) + email magic link. Sessions stored as httpOnly cookies.

Source lives in `webapp/` at the repo root (new). The webapp is its own pnpm workspace; the Rust workspace is unchanged.

## Information architecture

```
/                       Marketing / landing
/dashboard              List of user's strategies + live state summary
/strategies/new         Pick authoring mode (blocks / Python)
/strategies/[id]/edit   Editor (blocks or Python depending on mode)
/strategies/[id]/runs   Backtests and live runs, with timeline
/strategies/[id]/risk   Risk envelope + current consumption
/portfolio              Aggregated positions, P&L
/venues                 Connected venue accounts (CEX API keys, wallets)
/settings               Profile, risk defaults, billing
```

## Authoring modes

### Blocks editor

- Canvas of typed nodes matching the strategy-graph nodes (`source`, `indicator`, `condition`, `action`, `timer`, `var`).
- Palette is grouped by category, searchable.
- Edges are typed; the editor refuses invalid wirings (price into a boolean condition's `bool` slot, etc.).
- Inspector panel sets node parameters with input components per parameter type (asset picker, duration, percentage, market slug picker, …).
- Live strategy-graph preview pane (read-only JSON) for power users.
- "Import graph" lets users paste a strategy-graph document; the editor lays it out.

State machine:

```
edit → validate (local schema) → save draft → "Publish"
                                                │
                                                ▼
                              POST /strategies (strategy graph)
                                                │
                                                ▼
                              engine validator + risk check
                                                │
                              ┌─────────────────┴────────────────┐
                              ▼                                  ▼
                       run backtest                       deploy live
```

### Python editor

Two sub-modes:

1. **SDK mode (declarative).** User writes a `Strategy(...)` script. We execute it in the browser via Pyodide for instant feedback; the resulting strategy graph is shipped to the API. No long-running Python in the browser.
2. **Procedural mode (sandboxed).** User writes a script that imports `glitch` and calls its primitives. We upload the source to the engine; the engine runs it in a sandboxed worker. The editor still validates that imports are from the allowlist and that a `glitch.toml` risk envelope is present.

The editor has a "Compile to graph" view that shows the strategy graph derived from SDK mode, or the executed-primitive trace from procedural mode after a dry run.

### Mode switching

Switching from blocks → Python is lossless (the SDK form of any strategy graph is generated). Python → blocks is lossless only for SDK mode. Procedural-mode strategies stay in Python.

## Backtesting

- Pick a date range, capital, and venue policy.
- The engine runs the strategy graph against historical aggregator data.
- Streams progress and trades over WebSocket; the run page renders an equity curve, trade table, and the strategy graph with hotspots (which conditions fired, how often).
- Backtests are first-class objects with a permalink.

## Live runs

- Deploying requires a connected venue account (API keys for CEX, wallet for DEX, funded Polymarket proxy).
- Live state streams: orders, fills, position, P&L, risk consumption, logs.
- One "kill switch" per strategy, one global per account.

## API contract

REST + WebSocket, served by `glitch-api`. Full OpenAPI doc is the source of truth; selected endpoints below.

```
POST   /v1/strategies                  Submit strategy graph (creates or updates a draft)
POST   /v1/strategies/{id}/publish     Validate + freeze a version
POST   /v1/strategies/{id}/backtest    Start a backtest run
POST   /v1/strategies/{id}/deploy      Start a live run
POST   /v1/strategies/{id}/stop        Halt a live run
GET    /v1/strategies/{id}             Fetch metadata + latest strategy graph
GET    /v1/strategies/{id}/runs        List runs
GET    /v1/runs/{id}                   Run details
GET    /v1/portfolio                   Aggregated positions and P&L
GET    /v1/venues                      Connected venue accounts
POST   /v1/venues                      Connect a venue account
WS     /v1/streams/runs/{id}           Live run state stream
WS     /v1/streams/portfolio           Live portfolio stream
```

All strategy submissions carry the strategy-graph JSON. Procedural Python uploads include the source plus the `glitch.toml` envelope.

## Security boundary

- Engine trusts no input from the webapp. Every strategy graph is validated; every Python upload runs in a sandbox.
- API keys for CEX venues are stored encrypted at rest, used only by the engine, never returned to the webapp after creation.
- The webapp never has venue credentials in its bundle and never signs anything on-chain. Wallet integration uses session-scoped signing in the user's browser only when establishing or revoking the connection.
- Rate limits per account on API + WS.

## Telemetry

- PostHog for product analytics (page views, funnel, feature usage).
- Sentry for error tracking.
- Engine-side metrics surface to webapp dashboards via `glitch-api` (no direct Prometheus access from the browser).
