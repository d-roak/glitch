# JSONL Sink

`glitch_viz::sink::start_jsonl_sink()` persists market events to disk as newline-delimited JSON, one file per venue.

## Output Format

Events are written to `{output_dir}/{venue}.jsonl` — for example:

```
data_output/
├── binance.jsonl
├── polymarket.jsonl
└── uniswap.jsonl
```

Each line is a single JSON-serialized `MarketEvent`:

```json
{"Trade":{"venue":"binance","symbol":{"base":"BTC","quote":"USDT"},"price":"67432.51000000","qty":"0.00230000","is_buyer_maker":false,"timestamp":"2026-02-27T14:30:00.123Z"}}
{"QuoteUpdate":{"venue":"binance","symbol":{"base":"BTC","quote":"USDT"},"bid_price":"67432.50000000","bid_qty":"1.23400000","ask_price":"67432.51000000","ask_qty":"0.98700000","timestamp":"2026-02-27T14:30:00.124Z"}}
```

## API

```rust
pub fn start_jsonl_sink(
    rx: broadcast::Receiver<MarketEvent>,
    output_dir: PathBuf,
) -> JoinHandle<()>
```

- `rx` — a broadcast receiver (call `tx.subscribe()` to create one)
- `output_dir` — root directory for JSONL files (created automatically if missing)
- Returns a `JoinHandle` — the task runs until the broadcast channel closes

## Behavior

- **Creates output directory** if it doesn't exist
- **Appends** to files (safe across restarts — won't overwrite existing data)
- **Per-event error handling** — a write failure for one event doesn't crash the sink
- **Lag handling** — if the consumer falls behind the broadcast channel, dropped events are logged as a warning and processing continues
- **Graceful shutdown** — exits when the broadcast channel closes

## Reading Sink Data

```bash
# Tail live output
just sink-tail binance

# Count events per venue
just sink-ls

# Pretty-print recent events
just sink-last binance 10

# Parse with jq
cat data_output/binance.jsonl | jq 'select(.Trade) | .Trade.price'
```

## Note on Data Files

JSONL files in `data_output/` are not committed to git — the `.gitignore` excludes data files. These are ephemeral local captures for development and analysis.
