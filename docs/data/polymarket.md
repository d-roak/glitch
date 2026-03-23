# Polymarket Connector

Real-time prediction market data from Polymarket's CLOB (Central Limit Order Book) via WebSocket and REST APIs.

## WebSocket Feed

- **URL**: `wss://ws-subscriptions-clob.polymarket.com/ws/market`
- **Protocol**: JSON subscription on connect, PING keepalive every 10s

### Subscription

On connect, sends:

```json
{
    "assets_ids": ["asset_id_1", "asset_id_2"],
    "type": "market",
    "custom_feature_enabled": true
}
```

The `symbols` field in `ConnectorConfig` maps directly to `assets_ids` — these are Polymarket CLOB token IDs (large integers as strings).

### Events Emitted

| WS Event Type | MarketEvent | Details |
|---------------|-------------|---------|
| `"book"` | `QuoteUpdate` | Best bid/ask from orderbook snapshot |
| `"price_change"` | `QuoteUpdate` | Uses `best_bid`/`best_ask` from price change data |
| `"last_trade_price"` | `Trade` | Last executed trade with price, size, side |
| `"tick_size_change"` | *(logged)* | Warning log — tick size changed, orders may need updating |

All events are tagged with `Venue::Polymarket`. Symbols are formatted as `{token_id}/USD`.

### Keepalive

Sends `PING` text message every 10s. Server responds with `PONG`. Without this, the connection drops after ~10s.

## REST Clients

### Gamma API (`GammaClient`)

Base URL: `https://gamma-api.polymarket.com` — no auth required.

```rust
use glitch_data_polymarket::rest::GammaClient;
use glitch_data_polymarket::types::EventQuery;

let gamma = GammaClient::new();
let events = gamma.get_events(&EventQuery {
    active: Some(true),
    closed: Some(false),
    order: Some("volume".into()),
    tag_slug: Some("crypto".into()),
    limit: Some(10),
    ..Default::default()
}).await?;
```

Available tag slugs: `crypto`, `5m`, `15m`, `1h`, `daily`.

### CLOB Reader (`ClobReader`)

Base URL: `https://clob.polymarket.com` — no auth required.

```rust
use glitch_data_polymarket::rest::ClobReader;

let clob = ClobReader::new();
let book = clob.get_orderbook("TOKEN_ID").await?;
let mid = clob.get_midpoint("TOKEN_ID").await?;
let spread = clob.get_spread("TOKEN_ID").await?;
let price = clob.get_price("TOKEN_ID", "BUY").await?;
let last = clob.get_last_trade_price("TOKEN_ID").await?;
```

## Configuration

```toml
# config/base.toml
[data.polymarket]
enabled = true
asset_ids = []             # specific token IDs, or empty to auto-fetch
auto_fetch_limit = 10      # how many events to fetch per tag
tags = ["crypto", "5m", "15m", "1h", "daily"]
```

When `asset_ids` is empty, markets are auto-fetched from the Gamma API using the configured tags.

## Reconnection

Shared backoff strategy (via `util` module):
- Initial: 1s, max: 30s, attempts: 10
- Re-subscribes to assets on each reconnect
