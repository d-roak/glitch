# Prometheus Metrics

`glitch_viz::metrics::record_event()` extracts numeric values from each `MarketEvent` and records them via the `metrics` crate facade.

## Metrics

### Quote Metrics (from `QuoteUpdate`)

| Metric | Type | Description |
|--------|------|-------------|
| `quote_bid_price` | Gauge | Best bid price |
| `quote_ask_price` | Gauge | Best ask price |
| `quote_bid_qty` | Gauge | Quantity at best bid |
| `quote_ask_qty` | Gauge | Quantity at best ask |

### Trade Metrics (from `Trade`)

| Metric | Type | Description |
|--------|------|-------------|
| `trade_price` | Gauge | Last trade execution price |
| `trade_count` | Counter | Cumulative number of trades |

### Labels

All metrics are tagged with:

| Label | Example | Source |
|-------|---------|--------|
| `venue` | `"binance"`, `"uniswap"` | `event.venue().to_string()` |
| `symbol` | `"BTC/USDT"`, `"WETH/USDC"` | `event.symbol().to_string()` |

## Decimal Conversion

Prices and quantities are `rust_decimal::Decimal` internally. The metrics crate requires `f64`, so values are converted via `Decimal::to_f64()` with a fallback to `0.0`.

## Endpoint

The Prometheus HTTP endpoint is not started by this module — it must be set up by the application:

```rust
metrics_exporter_prometheus::PrometheusBuilder::new()
    .with_http_listener(([0, 0, 0, 0], 9000))
    .install()
    .unwrap();
```

Scrape with:

```bash
curl http://localhost:9000/metrics
```

Or use `just metrics-scrape`.

## Example Output

```
# HELP trade_price trade_price
# TYPE trade_price gauge
trade_price{symbol="BTC/USDT",venue="binance"} 67432.51

# HELP trade_count trade_count
# TYPE trade_count counter
trade_count{symbol="BTC/USDT",venue="binance"} 1547

# HELP quote_bid_price quote_bid_price
# TYPE quote_bid_price gauge
quote_bid_price{symbol="BTC/USDT",venue="binance"} 67432.50
quote_bid_price{symbol="WETH/USDC",venue="uniswap"} 2501.34
```
