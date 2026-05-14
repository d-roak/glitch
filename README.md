# Glitch

[![CI](https://github.com/d-roak/glitch/actions/workflows/ci.yml/badge.svg)](https://github.com/d-roak/glitch/actions/workflows/ci.yml)

Quant trading platform with two surfaces sharing one backend:

1. **Internal quant platform** — Rust monorepo for market data, execution, risk, and operator tooling across CEXs, DEXs, and prediction markets.
2. **Public webapp** — TypeScript app where external users author strategies via no-code visual blocks or Python; both compile to the same canonical strategy graph and run on the same engine.

See [docs/vision.md](docs/vision.md) for the long version and [docs/roadmap.md](docs/roadmap.md) for the phased plan.

## Structure

```
glitch/
├── knowledge/          Obsidian vault — papers, books, concept notes, MOCs
├── strategies/         Private submodule — Rust strategy crates
├── research/           Private submodule — exploratory notebooks
├── data/               Per-venue connector crates (Binance, Polymarket, Uniswap V3, …)
├── execution/          Broker adapters, execution engines, simulators
├── risk/               Limits, monitors, reports (skeleton — see roadmap Phase 1)
├── visualization/      TUI, Prometheus exporter, JSONL sink, dashboards
├── libs/               Shared libraries (core types, math, I/O)
├── infra/              Docker, CI/CD, migrations
├── docs/               Vision, architecture, roadmap, runbooks, API
├── tests/              Cross-system integration tests
└── config/             Environment and deployment configuration

# Coming per docs/roadmap.md:
#   glitch-aggregator        Venue normalization + order routing
#   glitch-strategy-engine   strategy-graph interpreter + Python sandbox bridge
#   glitch-api               REST + WebSocket gateway for the webapp
#   webapp/                  Next.js + React Flow + Monaco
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

### Webapp + API

```bash
# Public API gateway on :8080
just api

# Webapp dev server on :3000 (proxies /api/glitch/* → API)
just webapp

# Re-emit OpenAPI spec + regenerate the typed webapp client
just webapp-gen-api
```

Then open <http://localhost:3000>. The dashboard reads strategies, portfolio, and venues from the running API.

#### Waitlist (getwaitlist.com)

`POST /v1/waitlist` proxies signups to [getwaitlist.com](https://getwaitlist.com). The
Glitch waitlist id (`32819`) is hardcoded as the default, so `just api` works zero-config.
Override it for a different waitlist:

```bash
GLITCH_WAITLIST_ID=<your_id> just api
```

`GLITCH_WAITLIST_BASE_URL` overrides the upstream URL (used by the wiremock-backed tests
and useful for staging).

### Production deploy (Docker on a VPS)

Docker is only used in production. The full walkthrough is at
[docs/runbooks/deploy.md](docs/runbooks/deploy.md); the short version is:

```bash
ssh you@vps
git clone https://github.com/<owner>/glitch.git && cd glitch/infra/docker
cp .env.example .env && $EDITOR .env       # set GLITCH_DOMAIN
docker compose up -d --build
```

The stack is three containers (Rust API + Next.js webapp + Caddy reverse proxy with
auto Let's Encrypt). `just deploy-up`, `just deploy-logs`, and `just deploy-down`
wrap the compose commands.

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

## Documentation

- [docs/](docs/README.md) — full index
- [docs/vision.md](docs/vision.md) — product mission and principles
- [docs/architecture/overview.md](docs/architecture/overview.md) — system diagram and layers
- [docs/architecture/strategy-graph.md](docs/architecture/strategy-graph.md) — canonical strategy graph
- [docs/roadmap.md](docs/roadmap.md) — phased build plan

## Knowledge Base

The `knowledge/` directory is an [Obsidian](https://obsidian.md) vault. Open it as a vault in Obsidian for the graph view and Maps of Content. Start at `knowledge/Home.md` for the learning roadmap.
