# Market data

`quant.data.fetch_dataset` reads public Hyperliquid perpetual metadata, candles and funding history. It accepts `mainnet` or `testnet`, a native coin such as `BTC` or a qualified research symbol such as `xyz:GOLD`, a fixed documented interval, and a closed UTC-aligned historical range. It makes no signed request.

Native symbols are case-sensitive and can include lowercase letters, as in `kPEPE`. Requests and saved datasets preserve the exact exchange symbol; converting it to uppercase would select a different or nonexistent market.

Qualified symbols contain one lowercase alphanumeric DEX prefix beginning with a letter, a colon, and an uppercase asset symbol. Both parts have a maximum length of 32 characters. Asset symbols may also contain digits, dots, underscores and hyphens. Metadata requests include the prefix as `dex`; candle and funding requests preserve the complete qualified symbol. The symbol must match an active, non-delisted asset in that DEX's returned universe.

Qualified sources must report integer `collateralToken: 0`, the USDC collateral assumed by paper research. Missing, malformed or other collateral identifiers are rejected before historical data is fetched. Native metadata remains compatible with responses that omit this field. This extension permits public research on HIP-3 markets; order validation and execution remain native-only. The request routing follows the [Hyperliquid perpetual information API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/perpetuals).

The stored JSON carries schema version, selected source URL, fetch timestamp, raw candle fields and raw funding settlement timestamps. The loader rejects unknown or missing fields, duplicate JSON keys, inconsistent OHLC, gaps, duplicate bars, malformed values and incomplete funding coverage. It refuses a range beyond the documented 5000-candle limit rather than silently shortening it.

Funding settlements can have small timestamp jitter after their UTC hour. Validation maps each record to exactly one expected UTC hour and retains the exchange timestamp. Datasets are created with exclusive file creation so a result cannot silently overwrite its provenance.
