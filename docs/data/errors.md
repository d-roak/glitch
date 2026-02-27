# Error Handling

## DataError

Defined in `data/src/error.rs`. All connector errors are variants of this enum.

| Variant | Source | When |
|---------|--------|------|
| `WebSocket(tungstenite::Error)` | Binance, Polymarket | WebSocket protocol failures |
| `Json(serde_json::Error)` | All connectors | Message deserialization failures |
| `ConnectionClosed` | — | Explicit connection close |
| `MaxReconnects(u32)` | All connectors | Exhausted retry attempts (param = max retries) |
| `Url(url::ParseError)` | — | Invalid URL construction |
| `Rpc(String)` | UniswapV3 | Ethereum RPC errors (bad address, subscription failure) |
| `AbiDecode(String)` | UniswapV3 | Solidity event decoding failures |
| `Other(String)` | — | Catch-all for unclassified errors |

## Retry Strategy

All connectors share the same retry logic from `data/src/util.rs`:

```
Attempt 1: wait 1s
Attempt 2: wait 2s
Attempt 3: wait 4s
Attempt 4: wait 8s
Attempt 5: wait 16s
Attempt 6+: wait 30s (capped)
...
Attempt 11: DataError::MaxReconnects(10)
```

| Constant | Value | Purpose |
|----------|-------|---------|
| `INITIAL_BACKOFF` | 1 second | First retry delay |
| `MAX_BACKOFF` | 30 seconds | Backoff cap |
| `MAX_RETRIES` | 10 | Fail after this many attempts |

Backoff resets to `INITIAL_BACKOFF` on every successful connection.

## Per-Event vs Fatal Errors

- **Per-event errors** (bad JSON, decode failure): logged as warnings, stream continues
- **Connection errors** (WebSocket close, RPC disconnect): trigger reconnect with backoff
- **Fatal errors** (`MaxReconnects`): returned from the task, caller should handle
