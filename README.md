# Glitch

Quantitative trading infrastructure — market data, execution, and risk across CEXs, DEXs, and prediction markets.

## Structure

```
glitch/
├── knowledge/          Obsidian vault — learning resources, papers, books, concept notes
├── execution/          Order routing, broker adapters, execution engines
├── risk/               Risk control, position limits, monitoring
├── data/               Scrapers, pipelines, schemas, vendor adapters
├── visualization/      Dashboards, plots, reports
├── libs/               Shared internal libraries (core types, utils, math, I/O)
├── infra/              Docker, CI/CD, deployment scripts
├── docs/               Architecture docs, runbooks, API docs
├── tests/              Cross-cutting integration tests
└── config/             Environment and deployment configuration
```

## Quick Start

### Prerequisites

- [Rust](https://rustup.rs/) (stable)
- [just](https://github.com/casey/just) (command runner)

### Run the stack

```bash
# Check everything compiles
just check

# Run all tests
just test

# Live data feed (Binance WebSocket — no API key needed)
just feed

# With Uniswap V3 (requires an Ethereum WebSocket RPC URL)
just feed-uni wss://your-eth-ws-url

# Run a strategy (each strategy is its own crate)
just strategy my-strat
just strategy my-strat prod    # with prod config
```

### Observe

```bash
# Scrape Prometheus metrics
just metrics-scrape

# Tail raw JSONL events
just sink-tail binance

# Pretty-print last 5 events
just sink-last binance
```

## Knowledge Base

The `knowledge/` directory is an [Obsidian](https://obsidian.md) vault. Open it as a vault in Obsidian to navigate the interconnected notes, graph view, and Maps of Content.

Start at `knowledge/Home.md` for the complete learning roadmap.
