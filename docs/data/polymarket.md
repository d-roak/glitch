# Polymarket Connector

Real-time prediction market data from Polymarket's CLOB (Central Limit Order Book) WebSocket API.

## Connection

- **URL**: `wss://ws-subscriptions-clob.polymarket.com/ws/market`
- **Protocol**: JSON subscription on connect, then streaming events

## Subscription

On connect, sends:

```json
{
    "assets_ids": ["asset_id_1", "asset_id_2"],
    "type": "market"
}
```

The `symbols` field in `ConnectorConfig` maps directly to `assets_ids` — these are Polymarket market/asset identifiers (not traditional trading pairs).

## Events Emitted

| Event Type | MarketEvent | Details |
|-----------|-------------|---------|
| `"book"` | `QuoteUpdate` | Best bid/ask from orderbook snapshot |
| `"price_change"` | `QuoteUpdate` | Mid-market price (bid = ask = price, qty = 0) |

All events are tagged with `Venue::Polymarket`. Symbols are formatted as `{asset_id}/USD`.

## Message Parsing

The WebSocket can send either a JSON array of events or a single event object — the parser handles both formats.

For book events, only the first (best) bid and ask level are used. Both must be present for a `QuoteUpdate` to emit.

## Configuration

```rust
ConnectorConfig {
    symbols: vec![
        "21742633143463906290569050155826241533067272736897614950488156847949938836455".into(),
    ],
}
```

The `symbols` values are Polymarket condition IDs or asset IDs (large integers as strings).

## Reconnection

Same backoff strategy as Binance (shared `util` module):
- Initial: 1s, max: 30s, attempts: 10
- Re-subscribes to assets on each reconnect
