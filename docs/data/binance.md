# Binance Connector

Real-time market data from Binance via their combined WebSocket stream API.

## Connection

- **URL**: `wss://stream.binance.com:9443/stream?streams={streams}`
- **Protocol**: Combined stream — multiple subscriptions multiplexed on one connection
- **Streams per symbol**: `{symbol}@bookTicker` (best bid/ask) and `{symbol}@trade` (trades)

## Events Emitted

| Stream | MarketEvent | Fields |
|--------|-------------|--------|
| `@bookTicker` | `QuoteUpdate` | bid/ask price and quantity |
| `@trade` | `Trade` | price, quantity, `is_buyer_maker`, trade timestamp |

All events are tagged with `Venue::Binance`.

## Symbol Normalization

`normalize_binance_symbol()` converts Binance-format symbols (e.g. `"BTCUSDT"`) into `Symbol { base, quote }` by trying common quote currencies in order:

1. USDT, USDC, BUSD, BTC, ETH, BNB

Longest suffix match wins. Fallback: entire string as base with `"???"` quote.

## Configuration

```rust
ConnectorConfig {
    symbols: vec!["btcusdt".into(), "ethusdt".into()],
}
```

Symbols should be **lowercase** — the connector lowercases them anyway for stream URL construction, but the normalization for `Symbol` uppercases internally.

## Reconnection

Uses shared backoff from `util`:
- Initial delay: 1s
- Max delay: 30s (exponential doubling)
- Max attempts: 10

Reconnects on: WebSocket errors, close frames, stream termination. Backoff resets on successful connection.

## Keepalive

Responds to WebSocket `Ping` frames with `Pong` automatically.
