# Just Commands

[just](https://github.com/casey/just) is a command runner. Run `just` from the repo root to list all available recipes.

## Build & Check

| Command | Description |
|---------|-------------|
| `just check` | Type-check the whole workspace without building |
| `just build` | Full debug build |
| `just clean` | Remove `target/` |

## Test

| Command | Description |
|---------|-------------|
| `just test` | Run all workspace tests |
| `just test-pkg glitch-data` | Run tests for a single package |

## Lint & Format

| Command | Description |
|---------|-------------|
| `just fmt` | Auto-format all code |
| `just fmt-check` | Check formatting (no changes) |
| `just lint` | Run clippy with `-D warnings` |
| `just ci` | Run fmt-check + lint + test (same as CI) |

## Data Feeds

| Command | Description |
|---------|-------------|
| `just feed` | Start Polymarket feed (config-driven, stdout output) |
| `just tui` | Start Polymarket TUI (execution monitor + config) |
| `just tui-poly id1,id2` | Start TUI with specific asset IDs (skips config) |

### `just feed`

Reads `config/base.toml` and starts a Polymarket WebSocket feed:
- Uses `asset_ids` from config, or auto-fetches top markets by volume from configured tags
- Outputs events to stdout
- Writes events to `data_output/polymarket.jsonl`
- Exposes Prometheus metrics on `http://localhost:9000/metrics`

### `just tui`

Full TUI execution monitor with 5 tabs:
- **Markets** — live bid/ask/spread/last trade (human-readable names, not token IDs)
- **Orders** — open orders with fill progress
- **Fills** — trade history with lifecycle status
- **Log** — execution events, heartbeat, errors
- **Config** — view/edit settings, open market selector to add/remove markets

Market selections are saved to `config/base.toml` and persist across restarts.

## Visualization

| Command | Description |
|---------|-------------|
| `just metrics-scrape` | Curl the Prometheus endpoint (feed must be running) |
| `just sink-tail polymarket` | Live-follow the JSONL sink for a venue |
| `just sink-ls` | List sink files with event counts |
| `just sink-last polymarket 10` | Pretty-print the last N events from a venue sink |

### Prometheus Metrics Exposed

- `quote_bid_price`, `quote_ask_price` — latest bid/ask by venue + symbol
- `quote_bid_qty`, `quote_ask_qty` — latest bid/ask sizes
- `trade_price` — last trade price by venue + symbol
- `trade_count` — cumulative trade count by venue + symbol

### Typical Workflow

```bash
# Terminal 1: start the TUI
just tui

# Terminal 2: watch live JSONL events
just sink-tail polymarket

# Terminal 3: check metrics
just metrics-scrape
```
