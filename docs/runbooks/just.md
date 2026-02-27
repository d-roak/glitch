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
| `just feed` | Start live Binance feed (+ Uniswap V3 if `ETH_WS_URL` is set) |
| `just feed-uni wss://eth-mainnet.g.alchemy.com/v2/KEY` | Start feed with explicit Uniswap V3 RPC URL |

The feed example starts:
- A **Binance** connector streaming BTC/USDT trades + quotes
- A **Uniswap V3** connector streaming USDC/WETH swaps (if `ETH_WS_URL` is provided)
- A **JSONL sink** writing events to `data_output/<venue>.jsonl`
- A **Prometheus exporter** on `http://localhost:9000/metrics`

## Visualization

| Command | Description |
|---------|-------------|
| `just metrics` | Start the feed with Prometheus metrics on `:9000` |
| `just metrics-scrape` | Curl the Prometheus endpoint (feed must be running) |
| `just sink-tail binance` | Live-follow the JSONL sink for a venue |
| `just sink-ls` | List sink files with event counts |
| `just sink-last binance 10` | Pretty-print the last N events from a venue sink |

### Prometheus Metrics Exposed

- `quote_bid_price`, `quote_ask_price` — latest bid/ask by venue + symbol
- `quote_bid_qty`, `quote_ask_qty` — latest bid/ask sizes
- `trade_price` — last trade price by venue + symbol
- `trade_count` — cumulative trade count by venue + symbol

### Typical Workflow

```bash
# Terminal 1: start the feed + metrics
just feed

# Terminal 2: watch live events
just sink-tail binance

# Terminal 3: check metrics
just metrics-scrape
```
