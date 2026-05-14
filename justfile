# List available recipes
default:
    @just --list

# ── Build & Check ──────────────────────────────────────────────

# Check the entire workspace compiles
check:
    cargo check --workspace

# Build the entire workspace
build:
    cargo build --workspace

# Clean build artifacts
clean:
    cargo clean

# ── Test ───────────────────────────────────────────────────────

# Run all tests
test:
    cargo test --workspace

# Run tests for a specific package (e.g. just test-pkg glitch-data)
test-pkg pkg:
    cargo test -p {{pkg}}

# ── Lint & Format ──────────────────────────────────────────────

# Run clippy lints
lint:
    cargo clippy --workspace -- -D warnings

# Format code
fmt:
    cargo fmt --all

# Check formatting without modifying
fmt-check:
    cargo fmt --all -- --check

# Full CI check: fmt, lint, test
ci: fmt-check lint test

# ── Data Feeds ─────────────────────────────────────────────────

# Run the Polymarket feed (stdout, config-driven)
feed:
    cargo run --example feed -p glitch-data

# Run the Polymarket TUI (market selector → execution monitor)
tui:
    cargo run --example tui -p glitch-data

# Run TUI with specific asset IDs (skips selector)
tui-poly ids:
    POLYMARKET_ASSET_IDS={{ids}} cargo run --example tui -p glitch-data

# Run the trading bot (data + execution + strategy + TUI)
bot:
    cargo run --example bot -p glitch-data

# ── Visualization ──────────────────────────────────────────────

# Start Prometheus metrics endpoint (runs feed with metrics on :9000)
metrics:
    @echo "Prometheus metrics at http://localhost:9000/metrics"
    cargo run --example feed -p glitch-data

# Scrape current Prometheus metrics
metrics-scrape:
    curl -s http://localhost:9000/metrics

# Tail the JSONL sink output for a venue (e.g. just sink-tail binance)
sink-tail venue:
    tail -f data_output/{{venue}}.jsonl

# List JSONL sink files and their line counts
sink-ls:
    @if [ -d data_output ]; then wc -l data_output/*.jsonl 2>/dev/null || echo "No sink files yet"; else echo "No data_output/ directory — run 'just feed' first"; fi

# Pretty-print the last N events from a venue sink (default: 5)
sink-last venue n="5":
    tail -n {{n}} data_output/{{venue}}.jsonl | python3 -m json.tool --no-ensure-ascii

# ── Webapp + API ──────────────────────────────────────────────

# Run the public API gateway on :8080
api:
    cargo run -p glitch-api -- serve --addr 127.0.0.1:8080

# Run the webapp dev server on :3000 (proxies /api/glitch/* → API)
webapp:
    pnpm --dir webapp dev

# Build the webapp for production
webapp-build:
    pnpm --dir webapp build

# Emit the OpenAPI spec to docs/api/openapi.yaml
openapi:
    cargo run -p glitch-api -- emit-openapi docs/api/openapi.yaml

# Regenerate the webapp's typed API client from the OpenAPI spec
webapp-gen-api: openapi
    pnpm --dir webapp gen:api

# ── Deploy (docker, prod only) ───────────────────────────────

# Bootstrap infra/docker/.env from the example (no-op if it exists).
deploy-env:
    ./infra/docker/init-env.sh

# Build both production images locally (api + webapp).
deploy-build: deploy-env
    docker compose -f infra/docker/docker-compose.yml build

# Bring the stack up in the background.
deploy-up: deploy-env
    docker compose -f infra/docker/docker-compose.yml up -d --build

# Tail logs from all services.
deploy-logs:
    docker compose -f infra/docker/docker-compose.yml logs -f

# Stop and remove containers (keeps volumes).
deploy-down:
    docker compose -f infra/docker/docker-compose.yml down

# ── Strategies ────────────────────────────────────────────────

# Run a strategy by crate name (e.g. just strategy my-strat)
strategy name env="dev":
    GLITCH_ENV={{env}} cargo run -p {{name}}

