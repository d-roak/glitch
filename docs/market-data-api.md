# Market data API

The feeds server exposes read-only JSON under `/api/markets` with its existing
Host, Origin and proxy-token checks. Compose mock mode serves a synthetic
`BTC-USD` comparison across Hyperliquid BTC perpetual, Binance BTCUSDC spot and
Coinbase BTC-USD spot. The comparison uses a fixed synthetic USDC/USD ratio of 1.
The catalog retains each native symbol, quote currency and instrument type.
Every successful mock response carries `mock: true` and `label: "MOCK DATA"`.
Without an operator-configured capture, real-mode discovery returns an empty
catalog with `status: "not_supported"`.

| GET path | Query | Response |
| --- | --- | --- |
| `/api/markets` | None | `markets[]` with `pair`, `base`, `quote` and `venues[]`. Each venue has `id`, `kind`, `symbol`, `instrument` and `native_quote_currency`. Includes `retention_ms`, `quote_sample_ms` and the comparison assumption. |
| `/api/markets/{pair}/venues/{venue}/book` | None | `mid`, `imbalance`, `bids[]`, `asks[]`, `status`, `source_time_ms` and `time_basis`. Levels have `price`, `size` and `cumulative_size`. Imbalance is (total bid size − total ask size) divided by their sum. |
| `/api/markets/{pair}/venues/{venue}/trades` | None | `trades[]`, up to 50 ascending rows with `id`, `source_time_ms`, aggressor `side`, `price` and `size`. |
| `/api/markets/{pair}/venues/{venue}/candles` | `interval=5m\|15m\|1h\|4h` | `interval_ms` and ascending `candles[]` with `start_ms`, `end_ms`, `source_time_ms`, `open`, `high`, `low`, `close`, `volume` and `status`. Only complete, UTC-aligned buckets within retention are published. |
| `/api/markets/{pair}/venues/{venue}/stats` | None | `mark`, `oracle`, `funding`, `open_interest`, `volume_24h`, `funding_countdown`. Each stat has `status`. Available stats carry `value`, `unit`, `source_time_ms` and `time_basis`. Countdown adds `next_funding_time_ms`. |
| `/api/markets/{pair}/quotes` | Positive base `size` and `window=5m\|15m\|1h\|4h\|24h` | `pair`, `size`, `window_ms`, `reference_mid`, `venues[]` and `ranking[]`. A venue has `venue`, `fee` and ascending `points[]`. A point has `sample_time_ms`, `source_time_ms`, `time_basis`, `bid` and `ask`. Both sides have `status`. |
| `/api/markets/{pair}/depth` | None | `pair`, `reference_mid` and `venues[]`. Venue rows have `venue`, `status`, `source_time_ms`, `time_basis`, `fee`, `bids[]` and `asks[]`. Levels carry `offset_bps`, `price` and `cumulative_size`. Depth represents displayed, pre-fee book liquidity. |

Decimal prices, quantities, rates and basis points are JSON strings. Times are
Unix milliseconds. The source time is the venue timestamp where the wire schema
provides it. `time_basis: "receipt"` identifies synthetic receipt time on
timestamp-free messages. Trades use venue event time and candle source time is
the last included trade. Stats report a unit for each available value. The mock
24-hour volume figures are standalone venue fixtures. The funding countdown is
computed from the mock hourly schedule.

Successful quote sides carry fee-adjusted `price` and `gross_price` as
volume-weighted quote currency per base unit. A side with insufficient book size
reports `insufficient_depth` and `available_size`. It omits both prices. Fees
assume quote-currency taker charges on both sides. Set
`GLITCH_MARKET_MOCK_TAKER_BPS=4.5,10,60` in Hyperliquid, Binance, Coinbase order
to override the demo values. These are configurable assumptions for mock data.
The ranking includes only venues with two current, complete quotes at the
requested size. Each row gives the source time, fee-adjusted bid and ask, their
signed offsets from the reference, and `spread_bps`, sorted narrowest first.
The BTC-USD reference for quotes and depth is the Coinbase top-of-book midpoint, with
its venue, price, timestamp, time basis and status. Depth offsets are signed as
`10,000 × (level price − reference) / reference`. Cumulative size starts at each
venue's best price.

Mock history is generated for one-minute samples inside a rolling 24-hour
window. Each venue contributes one parsed trade per minute. Polls within the same
minute see the same book, trades and candles. The countdown follows server time.
The server stores no mock market samples on disk and materializes at most 1,440
points per venue per quote request. Consumers can render unavailable values as
gaps. Statuses include `ok`, `stale` (current observation more than two minutes
old), `missing`, `not_supported` (such as funding for spot) and
`insufficient_depth`. Unknown markets or venues return 404. Unsupported query
parameters return 400.

The wire fixtures use [Hyperliquid WebSocket subscriptions](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/subscriptions),
[Binance Spot WebSocket streams](https://developers.binance.com/en/docs/catalog/core-trading-spot-trading/api/ws-streams/~)
and [Coinbase Exchange WebSocket channels](https://docs.cdp.coinbase.com/exchange/websocket-feed/channels).
Venue kinds in the shared contract are `clob`, `amm` and `pamm`.
AMM connector work is tracked in #607 and dashboard work in #608.

## Mock pAMM venues

The catalog also lists `ETH-USDC` with `mock-pamm-a` and `mock-pamm-b`.
Their `book` endpoints expose a ladder of observed two-token swaps from
the same mock RPC sampler as `/api/connectors/evm/mock-quotes`. Each row shows
one observed side, with the actual base quantity and average USDC per ETH.
A buy uses ETH received as its base quantity. The opposite side is missing
at that observation, and prices are never interpolated between observations.
The response retains the block timestamp even as it ages, and labels the
historical fixture stale when appropriate. The mock output amounts represent
pool-fee-inclusive quotes. Quoter gas units are separate and do not estimate
a USDC cost. Reverts appear in `failures` with their original input token and
atomic input amount.

The `mock-pamm-a` trades endpoint maps validated swap logs from the same
synthetic block into ETH size and USDC per ETH, with sides from the pool
taker's perspective. The response includes the block number and hash, the
block timestamp, and its freshness. Rows are ordered by log index, with IDs
formed from transaction hash and log index. This single-block observation is
available as a stale sample once its timestamp ages. `mock-pamm-b` has no
configured swap source and its trades endpoint returns `not_supported`.

pAMMs have no public depth curve. Candles and market stats remain
`not_supported` because the block fixture supplies neither complete candle
intervals nor a rolling volume measure.

### ETH-USDC exact-base quote history

The comparison endpoint uses a separate synthetic pAMM quote fixture with a
bid and ask for the same base quantity. Venue A samples 0.01, 0.1, 1, 10 and
100 ETH. Venue B samples the first four sizes. Other sizes return
`not_supported` for the relevant venue, without prices or source timestamps.
Exact-size matching uses decimal equality. No quotes are interpolated.

Each supported size has a deterministic minute series bounded by the same
24-hour window as the CLOB mocks. Its time basis is `synthetic_quote`.
Reported prices include a synthetic pool fee in the fixture amounts. The
fee breakdown, pre-fee price and gas cost are unavailable. The venue book
and trades endpoints continue to show their separate block-pinned fixtures.
Current quotes with both sides enter the spread ranking against the AMM
reserve midpoint.

## Mock public AMM

`ETH-USDC` also lists `mock-amm`, a synthetic constant-product pool. The
backend parses timestamped reserve snapshots with 1,000 ETH and a deterministic
USDC reserve. `time_basis: "synthetic_snapshot"` identifies their minute-aligned
source times. Its `book` response includes both reserves and a two-sided
exact-base quote ladder. The `quotes` endpoint samples the same curve once per
minute in the requested rolling window. pAMM depth rows report
`not_supported`.

The fixture assumes a 30 bps input fee. With base reserve `x`, quote reserve
`y`, requested base size `q` and fee multiplier `m = 0.997`, the net average
sell price is `y*m/(x+q*m)` and the net average buy price is `y/((x-q)*m)`.
The gross price uses `m = 1`. Gas is excluded. Buys at or above the base
reserve return `insufficient_depth`.

Quotes and depth use the current pre-fee reserve ratio `y/x` as their
reference. Pool depth samples the pre-fee marginal price
`x*y/(x±q)^2` at cumulative sizes 0.01, 0.1, 1, 10 and 100 ETH.
These are points on the pool curve. Candle, trade and stats routes remain
unsupported because the fixture supplies reserve snapshots only.

## Operator-provided Uniswap V2 captures

In real feeds mode, set `GLITCH_MARKET_REPLAY_FILE=market-replay.json` and
place the operator-prepared file directly under the feeds archive root
(`/var/lib/glitch/real` in Compose). The setting accepts only that basename.
The reader opens it relative to the archive directory and refuses symlinks.
The setting defaults to empty. The server validates and loads the file once
at startup and refuses it in mock mode. Restart the feeds process to load a
new capture. No provider, wallet, or network access is required by this reader.

The capture is an object containing `chain_id: 1`, `contract` (the Ethereum
mainnet WETH/USDC pair `0xb4e16d0168e52d35cacd2c6185b44281ec28c9dc`), and
`snapshots` (1–1,440 observations in increasing block and time order).
Each observation has:

| Field | Value |
| --- | --- |
| `block_number` | Positive JSON integer |
| `block_hash` | 32-byte hexadecimal block hash with `0x` prefix |
| `block_timestamp_ms` | Unix milliseconds derived from that block header |
| `get_reserves_result` | Raw `eth_call` result for `getReserves()` at that same block hash |

Supply independently verified captures from a trusted source. The reader
validates their shape and pool identity but cannot authenticate historical
block hashes or prove the RPC calls were pinned. The file is capped at 1 MiB.
Reserve 0 is USDC (6 decimals), reserve 1 is WETH (18 decimals).
Use the block header time for observation freshness. The contract's third
return value is its wrapping last reserve update time.
[Uniswap V2 Pair implementation](https://github.com/Uniswap/v2-core/blob/master/contracts/UniswapV2Pair.sol)

The real catalog contains `ETH-USDC/uniswap-v2`. The quote ladder and reference
depth use the newest captured block and retain its timestamp after it goes
stale. The requested history window ends in the minute of the newest capture.
Each minute uses its last observed block, and empty minutes have explicit
missing sides. The indicative continuous curve includes the 30 bps pool fee
in average quotes, excludes gas and on-chain atomic rounding, and reports
pre-fee marginal depth. A stale snapshot is excluded from current rankings.
Captures supply reserves only, so candles, trades, and market stats return
`not_supported`.
