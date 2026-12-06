# Market data

`quant.data.fetch_dataset` reads public Hyperliquid perpetual metadata, candles and funding history. It accepts `mainnet` or `testnet`, a native coin such as `BTC` or a qualified research symbol such as `xyz:GOLD`, a fixed documented interval, and a closed UTC-aligned historical range. It makes no signed request.

Native symbols are case-sensitive and can include lowercase letters, as in `kPEPE`. Requests and saved datasets preserve the exact exchange symbol; converting it to uppercase would select a different or nonexistent market.

Qualified symbols contain one lowercase alphanumeric DEX prefix beginning with a letter, a colon, and an uppercase asset symbol. Both parts have a maximum length of 32 characters. Asset symbols may also contain digits, dots, underscores and hyphens. Metadata requests include the prefix as `dex`; candle and funding requests preserve the complete qualified symbol. The symbol must match an active, non-delisted asset in that DEX's returned universe.

Qualified sources must report integer `collateralToken: 0`, the USDC collateral assumed by paper research. Missing, malformed or other collateral identifiers are rejected before historical data is fetched. Native metadata remains compatible with responses that omit this field. This extension permits public research on HIP-3 markets; order validation and execution remain native-only. The request routing follows the [Hyperliquid perpetual information API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/perpetuals).

The stored JSON carries schema version, selected source URL, fetch timestamp, raw candle fields and raw funding settlement timestamps. The loader rejects unknown or missing fields, duplicate JSON keys, inconsistent OHLC, gaps, duplicate bars, malformed values and incomplete funding coverage. It refuses a range beyond the documented 5000-candle limit rather than silently shortening it.

Funding settlements can have small timestamp jitter after their UTC hour. Validation maps each record to exactly one expected UTC hour and retains the exchange timestamp. Datasets are created with exclusive file creation so a result cannot silently overwrite its provenance.

## Public request pacing

Every public `/info` request through `quant.data._post` reserves a shared budget before contacting Hyperliquid. The local sliding-window ceiling is 240 weight per 60 seconds, with at least 100 ms between admitted requests. This is one fifth of the currently documented 1200-weight IP limit. Metadata costs 20, supported cheap account/book requests cost 2, and history requests reserve a pessimistic 120. Candle requests reserve 104, including the full 5000-row response allowance. The extra reservation avoids undercounting a large response. See [Hyperliquid rate limits](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/rate-limits-and-user-limits).

Processes owned by the same local user share `~/.cache/glitch/public-info-rate-limit.json` under an exclusive POSIX file lock. Mainnet and testnet share this conservative local allowance. The file contains request times, weights and cooldown only; it stores no responses or account identifiers. It is independent of wallet configuration. Other users, machines, programs and SDK clients sharing the same public IP are outside this limiter, so 429 responses remain possible. Account snapshots retain their existing five-second acquisition bound and fail closed if pacing makes them too slow. Do not loosen their freshness checks to accommodate throttling.

`public_request_budget(max_requests=40)` bounds a research run's HTTP attempts, including failures and retries. Nested contexts cannot reset an outer budget. The context defaults to stopping on the first 429; research runners should stop further collection and preserve completed datasets. Outside a context, legacy callers make at most three attempts, with fallback cooldowns of 15, 30 and 60 seconds. `Retry-After` seconds and HTTP dates can extend these delays. A cooldown longer than 60 seconds is persisted without automatically retrying that failed call. Final 429 responses also persist the cooldown for other processes. Waiting callers sleep in chunks of at most 60 seconds.

This layer never caches responses: books, account state and fee metadata remain fresh requests. Historical dataset reuse belongs to the research runner and must validate exact range, symbol and provenance. Malformed pacing state or a backwards wall-clock step stops requests. If the state file is damaged, stop all local collectors and inspect it before recovery; do not delete it to bypass an active exchange cooldown. Tests use a temporary state file and a simulated clock; they send no exchange requests and do not sleep.

## Rust tick schema

The workspace crate `crates/glitch-data` exposes `tick::schema::parse_message` for offline validation of public BBO, L2, trade, acknowledgement and heartbeat frames. Pass the exact declared market allowlist and persist only the returned payload, which excludes trade user addresses. The caller still compares acknowledged speed with its subscription declaration. The parser compares book prices as decimals and preserves their original strings.

The Python collector still uses `quant.tick_schema`. Rust parity currently covers the public Python tick-schema test cases and additional exact-ordering cases. JSON counters use Rust's `u64` bounds, input must already be UTF-8, and decimal text uses ASCII digits. Rust returns typed rejection categories. Dataset models, saved-dataset compatibility and Arrow export remain pending.

### Rust public HTTP transport

`glitch-collect` exposes a blocking, typed public client for the Hyperliquid
collection requests. Each run uses a client with a mutable request budget
(default 40). Nested scopes spend one attempt from every enclosing budget.
Mainnet, testnet, and Python share the same POSIX-locked pacing file and
weighted allowance. A 429 persists a shared cooldown and stops the client.
A 451 stops the client immediately. The client follows no redirects and
makes no automatic retries.

The Rust boundary validates JSON syntax, duplicate keys, and response size.
Dataset construction, endpoint-specific validation, and research cache
workflows still run through the Python collectors.

## Perpetual dex registry

```sh
mkdir -p datasets
uv run python -c 'from quant.cli import main; raise SystemExit(main())' \
  fetch-perp-dexs --network mainnet --output datasets/perp-dexs-2026-12-06.json
```

This command makes one paced public `perpDexs` request and saves a separate,
versioned JSON snapshot with the endpoint, network, and UTC observation date
(`source_date`). Keep dated snapshots to track registry changes. The command
requires a new output file and warns when a HIP-3 dex has neither a direct
oracle updater nor a `setOracle` delegate.

Use `quant.perp_dexs.load_perp_dexs(path)` to validate and read the snapshot
offline. Tuple positions match the registry indices. Index zero is native,
with oracle prices published by Hyperliquid validators. On HIP-3 dexes,
`oracle_writers` reports the distinct configured writer addresses and
`missing_oracle_writers` flags an empty set. `clamp(asset)` accepts the
exact registry key, such as `para:10Y`, and returns a `Decimal` fraction
or `UNKNOWN_CLAMP` (the string `"unknown"`). Treat the snapshot as evidence
for its observation date. It does not identify a protocol default clamp,
verify writer activity, or establish when a configuration took effect.
