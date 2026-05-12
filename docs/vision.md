# Vision

Glitch is a quant trading platform with two product surfaces sharing one backend:

1. **Internal quant platform** — the Rust monorepo we use ourselves: real-time data, execution, risk, strategy research, and operator tooling across CEXs, DEXs, and prediction markets.
2. **Public webapp** — a TypeScript app that lets external users build trading strategies on top of the same aggregated venues, using either a no-code visual block editor or Python code. Both surfaces compile to a single canonical backend representation.

The platform should feel native to a quant on the inside and approachable to a DeFi/CeFi power user on the outside, without forking the engine.

## Why one backend

The temptation is to build two systems: a serious one for us, a toy one for end users. We don't want that. Strategies authored in the webapp run through the same data feeds, the same broker adapters, the same risk checks, and the same execution kernel that our internal strategies do. Operationally that means:

- One source of truth for "what is a strategy"
- One place to fix bugs, add venues, or tune execution
- Internal research can be promoted to user-facing templates with no rewrite
- A user-shipped feature (e.g. a new indicator) is automatically available to us

## Product surfaces

### Internal quant platform

Already underway. Owns the hard parts:

- Connector crates per venue (Binance, Polymarket, Uniswap V3, …)
- `Broker` trait + venue-specific implementations
- Risk crate (limits, monitors, reports)
- TUI execution console
- Prometheus + JSONL observability
- Strategy crates in a private submodule

See [architecture/internal-platform.md](architecture/internal-platform.md).

### Public webapp

A hosted product where external users author and run strategies against the aggregated venue layer. Two authoring modes:

- **No-code visual blocks** — drag-and-drop graph editor. Nodes are sources, indicators, conditions, and actions. Risk constraints are first-class.
- **Python** — a Python SDK whose primitives emit the same graph (declarative), and an optional sandboxed runtime for procedural Python that calls the same engine.

Example strategies a user should be able to express in either mode:

- "If BTC drops 10% from its 1h high, buy BTC perp with 10× leverage risking 5% of portfolio."
- "If BTC drops under $80k, place a $200 buy on the NO side of the matching Polymarket 10-minute market."
- "Every 15m, rebalance toward an equal-weighted basket of {BTC, ETH, SOL}; max drawdown 8%."

See [architecture/webapp.md](architecture/webapp.md) and [architecture/strategy-graph.md](architecture/strategy-graph.md).

## Principles

- **One graph, two surfaces.** No-code and Python must be lossless round-trips through the canonical strategy graph.
- **Aggregated venues, not exchange-specific UX.** Users say "buy BTC 10×"; the aggregator picks the venue.
- **Risk is not optional.** Every strategy carries machine-checked risk constraints. The engine refuses orders that violate them.
- **Public webapp can never crash the engine.** User code runs in a sandbox; the engine talks to it through bounded channels.
- **Rust backend, TypeScript frontend.** No JS on hot paths. No Rust in the browser.
- **Public docs and public code never reference internal strategies or research.**

## Non-goals (for now)

- Full retail UX polish (charts, social feeds) — engine and authoring come first.
- Cross-chain bridging or wallet management beyond what venues require.
- A marketplace for paid strategies — possible later, out of scope for the initial build.
