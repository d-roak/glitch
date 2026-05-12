# Architecture Overview

Glitch is a Rust backend (the *engine*) plus a TypeScript public webapp (the *console*). The internal quant team and external webapp users both submit strategies to the same engine, expressed in the same canonical strategy graph.

```
┌────────────────────────────┐     ┌────────────────────────────┐
│ Internal operators         │     │ External webapp users      │
│  • TUI                     │     │  • No-code block editor    │
│  • CLI / notebooks         │     │  • Python SDK + sandbox    │
│  • Private strategy crates │     │                            │
└─────────────┬──────────────┘     └─────────────┬──────────────┘
              │                                  │
              │            Strategy Strategy graph (JSON)    │
              │  ┌────────────────────────────┐  │
              └─►│   Strategy Engine (Rust)   │◄─┘
                 │  • strategy-graph interpreter          │
                 │  • Python sandbox bridge   │
                 │  • Risk pre-trade checks   │
                 │  • Order router            │
                 └──────────────┬─────────────┘
                                │
            ┌───────────────────┴───────────────────┐
            │                                       │
            ▼                                       ▼
   ┌─────────────────┐                  ┌──────────────────────┐
   │ Aggregator      │                  │ Risk Service         │
   │  • Market data  │                  │  • Limits            │
   │  • Order route  │                  │  • Monitors          │
   │  • Symbol map   │                  │  • Reports           │
   └────────┬────────┘                  └──────────────────────┘
            │
   ┌────────┴────────┐
   ▼                 ▼
 CEX connectors    DEX connectors    Prediction-market connectors
 (Binance, …)      (Uniswap V3, …)   (Polymarket, …)
```

## Layers

| Layer | Crates / packages | Role |
|---|---|---|
| Connectors | `glitch-data-binance`, `glitch-data-polymarket`, `glitch-data-uniswap`, `glitch-execution-polymarket`, … | Venue-specific data + execution. Independent crates. |
| Aggregator | `glitch-aggregator` (new) | Unifies venues into "asset universes" and routes orders. See [aggregators.md](aggregators.md). |
| Strategy engine | `glitch-strategy-engine` (new), `strategies/_template` | strategy-graph types, interpreter, Python bridge, scheduler. See [strategy-graph.md](strategy-graph.md). |
| Risk | `glitch-risk` | Pre-trade checks and post-trade monitoring. |
| Observability | `glitch-viz` | Prometheus metrics, JSONL sink, TUI. |
| Public API | `glitch-api` (new) | REST + WebSocket gateway used by the webapp. |
| Webapp | `webapp/` (TypeScript) | No-code editor, Python authoring, dashboards. See [webapp.md](webapp.md). |

The connector and observability layers already exist. The aggregator, strategy engine, public API, and webapp are the new work — see [roadmap.md](../roadmap.md).

## Surfaces

Same engine, different entry points.

### Internal

- Strategies live in the private `strategies/` submodule as Rust crates. They implement `Strategy` or `OrderStrategy` and run directly in the engine without going through the strategy graph. This stays for advanced research and latency-sensitive logic.
- Internal users may *also* submit graph-based strategies (no-code or Python) for experimentation.

### Public

- All public strategies are graph-based strategies. There is no path for an external user to ship Rust into the engine.
- The webapp talks to `glitch-api`. The API authenticates the user, validates the strategy graph (including risk constraints), and submits it to the engine.

## Invariants

- **Engine never trusts user input.** Every graph submission is validated against a schema and a static risk-budget check before any data feed is wired up.
- **Sandboxed Python.** Free-form Python runs in an isolated worker process (no filesystem, no network beyond the engine bridge). The bridge speaks a narrow protocol whose surface area equals the strategy graph.
- **Bounded resources per strategy.** CPU time, memory, event-queue depth, and order rate are capped. Violations stop the strategy and notify the user.
- **Risk-first execution.** No order leaves the engine without passing pre-trade checks. Position limits and circuit breakers are enforced by `glitch-risk`, not by the strategy.

## Process topology (target)

```
┌──────────────────────────────────────────────────┐
│ engine-host (Rust binary)                        │
│  • runs aggregator                               │
│  • runs strategy engine                          │
│  • runs risk service                             │
│  • exports metrics, JSONL                        │
└────────┬─────────────────────────────────────────┘
         │ Unix socket / gRPC
         │
┌────────┴───────────┐    ┌────────────────────────┐
│ python-worker pool │    │ glitch-api (HTTP/WS)   │
│  • PyO3 or subproc │    │  • auth                │
│  • per-strategy    │    │  • graph submission       │
└────────────────────┘    │  • live state stream   │
                          └────────────┬───────────┘
                                       │
                                       ▼
                                ┌──────────────┐
                                │ webapp (TS)  │
                                └──────────────┘
```

`engine-host` is the only process with direct venue connectivity. The API and Python workers talk to it over local IPC. This keeps the trust boundary tight.

## Where to read next

- [strategy-graph.md](strategy-graph.md) — the canonical strategy graph.
- [aggregators.md](aggregators.md) — venue normalization and order routing.
- [webapp.md](webapp.md) — public webapp design.
- [internal-platform.md](internal-platform.md) — current internal stack and gaps.
- [../roadmap.md](../roadmap.md) — implementation phases.
