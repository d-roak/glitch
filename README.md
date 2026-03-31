# Glitch

[![CI](https://github.com/d-roak/glitch/actions/workflows/ci.yml/badge.svg)](https://github.com/d-roak/glitch/actions/workflows/ci.yml)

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

## Integration Tests

The strategy pipeline integration tests live in `tests/integration/` and require Python 3.10+ with pytest.

```bash
# Install dependencies (one-time)
pip install pytest

# Run all integration tests
pytest tests/integration/

# Run with verbose output
pytest tests/integration/ -v

# Run with coverage (requires pytest-cov)
pip install pytest-cov
pytest tests/integration/ --cov=tests/integration --cov=risk --cov-report=term-missing
```

The tests wire together a deterministic, network-free simulation of the full strategy pipeline:
`MockDataSource → SignalEngine → PaperBroker → (LimitChecker + PnLTracker)`

No live API calls are made. Fixture data is in `tests/fixtures/`.

## Knowledge Base

The `knowledge/` directory is an [Obsidian](https://obsidian.md) vault. Open it as a vault in Obsidian to navigate the interconnected notes, graph view, and Maps of Content.

Start at `knowledge/Home.md` for the complete learning roadmap.
