# Market data API

The feeds server exposes read-only JSON under `/api/markets` with its existing
Host, Origin and proxy-token checks. Compose mock mode serves a synthetic
`BTC-USD` comparison across Hyperliquid BTC perpetual, Binance BTCUSDC spot and
Coinbase BTC-USD spot. The comparison uses a fixed synthetic USDC/USD ratio of 1.
The catalog retains each native symbol, quote currency and instrument type.
Every successful mock response carries `mock: true` and `label: "MOCK DATA"`.
Real-mode discovery returns an empty catalog with `status: "not_supported"`
unless a live source is explicitly enabled.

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
pool-fee-inclusive quotes. The book includes the pinned block hash, quoter gas
units, and an estimated base-fee component in wei when the header provides a
base fee. The estimate excludes priority fees and other transaction costs. Reverts appear in `failures` with their original input token and
atomic input amount.

The `mock-pamm-a` trades endpoint maps validated swap logs from the same
synthetic block into ETH size and USDC per ETH, with sides from the pool
taker's perspective. The response includes the block number and hash, the
block timestamp, and its freshness. Rows are ordered by log index, with IDs
formed from transaction hash and log index. The costs label identifies the
data as pool token deltas and marks transaction gas and itemized fees unavailable. This single-block observation is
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

## Mock public AMMs

The ETH-USDC catalog lists two WETH/USDC pools. Both use local JSON-RPC
`eth_call` reply fixtures with ABI-encoded words and a fixed synthetic block
tag. API source times are minute-aligned synthetic snapshot times. The v2
reserve varies deterministically by minute, and the same v3 state is repeated
throughout the mock window. The pool book routes expose exact-base quote
ladders. The comparison quote route uses the requested exact WETH amount in
each direction, spending WETH on a sell and receiving WETH on a buy.

| Venue | Pool state | Quote rounding | Cumulative depth |
| --- | --- | --- | --- |
| `mock-amm` | V2 `getReserves`, 30 bps input fee | Output floors to atomic USDC, exact-output input divides and adds one atomic USDC | Pre-fee marginal curve at 0.01, 0.1, 1, 10 and 100 WETH |
| `mock-v3` | V3 `slot0`, active liquidity, fee tier, tick spacing, one bitmap word and initialized ticks | Each swap step rounds input and fee up and output down, then updates active liquidity at the tick | Pre-fee cumulative WETH and marginal price at initialized boundaries in the fixture |

The API converts atomic USDC amounts to average prices rounded to eight
decimal places. Gross prices rerun the same size without fees. When a
fee-inclusive v3 sell fits but its fee-free counterpart exceeds the window,
only the net price is available. Sizes outside supported liquidity return
`insufficient_depth`; sells that round down to zero USDC report
`not_supported`. Depth offsets use the v2 pre-fee reserve midpoint as a common
reference. Pool trades, candles and stats remain unsupported.

The mock v3 decoder covers one WETH/USDC bitmap word with positions closing
inside that word on both sides. Collection across words, live RPC access, gas,
transfer taxes, hooks and other curves are outside this fixture. Tests check
v2 library rounding, published v3 swap-step vectors and independent rational
quotes crossing initialized ticks.

- [Uniswap v2 periphery quote formulas](https://github.com/Uniswap/v2-periphery/blob/master/contracts/libraries/UniswapV2Library.sol)
- [Uniswap v3 core swap-step vectors](https://github.com/Uniswap/v3-core/blob/v1.0.0/test/SwapMath.spec.ts)

## Opt-in live spot markets

In real mode, set `GLITCH_MARKET_COINBASE_TAKER_BPS` to an explicit decimal
from 0 to 1,000 to enable the live market source. An empty value leaves the
source off. Compose forwards the setting and mock mode uses its own settings.
The configured number is a quote-currency taker fee assumption. It should
reflect the intended research fee tier. Set `GLITCH_MARKET_SPOT_PAIRS`
to a comma-separated selection from `BTC-USD,ETH-USD,SOL-USD`. The default is
`BTC-USD`. Empty selections, duplicate pairs and unsupported pairs fail
startup when the source is enabled. Compose forwards the pair setting.
All selected pairs use the same fee assumption.

A background worker makes one public level-2 book request per configured
pair each minute.
It uses the shared Coinbase rate limiter and bounded response reader. The real-mode
container stores limiter state under its writable archive. Requests
to the feeds API only read the cache. HTTP 429, 451, 401 and 403 stop polling for all configured pairs
until operator restart. Malformed, auction, crossed and regressed snapshots
leave the cache unchanged.

The live catalog lists the configured spot pairs. The book, quote and depth
routes return `mock: false`, with venue timestamps for validated books. Each
in-memory snapshot keeps at most the best 100 aggregated levels per side.
Quotes beyond that visible size return `insufficient_depth`. Depth and quote
ranking use the midpoint for the requested pair.

Each poll also makes one bounded request to the public
[Coinbase Exchange trades endpoint](https://docs.cdp.coinbase.com/api-reference/exchange-api/rest-api/products/get-product-trades)
for the latest 50 trades per pair. The trades route serves the last validated
page from memory, in ascending source time with trade ID as a tie-breaker.
Coinbase reports the maker side; the API exposes the opposite, aggressor
side. Prices and base-asset sizes are exact decimal strings. The response includes
the newest venue timestamp and the page receipt timestamp separately.
`coverage: "latest_page"` identifies a sampled page. Polls can miss trades,
so the page cannot establish total market volume. Duplicate IDs within a page,
malformed rows and regressed pages leave the cache unchanged. A page is
stale when its newest trade is over two minutes old. Rows older than 24 hours
are omitted, and the route reports `missing` if no eligible page is visible.
The cache starts empty after restart.

Each cycle also polls the public
[Coinbase Exchange product stats endpoint](https://docs.cdp.coinbase.com/api-reference/exchange-api/rest-api/products/get-product-stats)
with a five-second deadline and the shared request limiter. The stats route
reports 24-hour `volume` in the requested pair’s base asset, preserving decimal precision.
The response has no venue timestamp, so `time_basis: "receipt"` identifies
the time used for freshness. Volume starts as `missing`, becomes `stale`
after two minutes, and returns to `missing` after 24 hours without a valid
sample. Invalid responses keep the previous sample until it expires. Mark,
oracle, funding, open interest and funding countdown return `not_supported`
for this spot market.

The same worker polls public candles for each configured pair after the
five-minute bucket ends, allowing at least ten seconds for publication.
Each scheduled cycle makes at most one candle request per pair. It skips
the window once a validated page containing its newest completed bucket
has been stored. A failed request, rejected page or lagging response leaves
the window eligible on the next scheduled cycle. Access and rate-limit
failures retain the same polling stop behavior as other resources.
Each request covers up to 24 hours (288 native candles) with a five-second
deadline. Validated pages merge by five-minute bucket in a rolling 24-hour
in-memory cache. Sparse or unsuccessful polls preserve earlier observations
within that window. A changed row replaces its
previous version. Identical rows preserve their receipt time. No cache
survives a restart. Higher intervals (15m, 1h and 4h) combine complete,
contiguous, UTC-aligned five-minute candles with exact decimal OHLC and base
volume. Missing intervals produce explicit gap rows with no price or
volume. Bucket end is the source time. Each populated row reports
`received_at_ms`, the latest receipt time among its constituents. The
response reports the latest receipt time among its populated rows. If
the latest expected interval is still missing after one five-minute
step plus the publication grace, older candles are marked stale at the
response level.

History retains at most one snapshot per receipt minute for the latest 1,440
minute buckets. It starts empty on restart. Quote points carry their actual
receipt time as `sample_time_ms` and the venue's time as `source_time_ms`.
Minutes without a snapshot produce missing points. The current book and depth
become stale when their venue time is more than two minutes old and become
missing after retention. The current ranking only uses a fresh observation
from the current minute. Historical points use freshness at receipt time.

The live trade route also accepts `window=5m|15m|1h|4h|24h`.
It merges retained pages by trade ID and returns up to the newest 1,000
unique trades, ordered by source time and then ID. If overlapping pages
repeat an ID, the first visible observation is used. Responses include
`coverage: "sampled_pages"`, `window_ms` and `truncated` (whether the
response row cap omitted trades). Nonempty responses include
`latest_page_received_at_ms` for the latest contributing page and
`source_time_ms` for the newest returned trade. Freshness follows that
trade. An empty window reports `missing`.

The in-memory cache retains at most 1,440 pages received in the trailing
24 hours and starts empty after restart. A window filters by trade source
time. Sampled history has collection gaps because the upstream endpoint
returns only a recent page at each poll. The history query makes no additional
upstream requests and does not change the default latest-page response.

The live stats route accepts `window=5m|15m|1h|4h|24h` to return the
sampled `volume_24h` series. The response includes `window_ms`,
`sample_interval_ms` and ascending `points` with `sample_time_ms` at each UTC
minute boundary, including the current minute. Each point has a `volume_24h`
object with the same fields as the latest-value response. Its
`source_time_ms` is the actual receipt time. The newest accepted observation
wins within a minute. Minutes without a sample report `missing`, with no
value or source time. An observed zero is a valid sample.

The history shares the existing in-memory polling cache and starts empty
on restart. It contains at most 1,440 returned minute buckets. Each observed
value is the upstream trailing 24-hour volume at receipt time. These values
overlap and cannot be summed to calculate volume over the selected window.
The request does not trigger an upstream call.

## Normalized recording and replay

The embedded `config/live-sources.toml` defaults every venue's `real` flag to
false. Pass `--live-sources FILE` to `serve` to load a validated replacement.
Outside mock mode `serve` streams every instrument of each `real = true`
venue into the archive. Binance real mode requires
`terms = "binance-terms-of-use-v1"`; archive terms acceptance does not enable
live collection. `GET /api/live/venues` lists configured venues, and non-mock
`GET /api/health` includes the same list as `live_venues`. Each venue row has
`state` (`disabled`, `connecting`, `live`, `degraded`, `blocked`),
`blocked_reason` (`http_418`, `http_429`, `http_451`, `stream_error`),
`terms_accepted`, the newest `last_message_ms`, the highest `latency_ms`,
summed `reconnect_count` and `gap_count`, and `streams`: one row per
instrument with its own state (`connecting`, `live`, `reconnecting`, `blocked`),
counters, `records` and `books`. Import and replay do not update these.

Import a local batch into an existing archive root with
`glitch-feeds recordings-import config/live-sources.toml ARCHIVE_ROOT hyperliquid BTC < events.ndjson`.
Use the same config and archive root for import and serving. Each line contains
`received_ms`, optional `venue_ms`, and an `event` object. Event variants are:

| Kind | Fields |
| --- | --- |
| `book` | `bids` and `asks`, each containing ordered levels with string `price` and `size` |
| `trade` | Nonnegative integer `id`, optional aggressor `side` (`buy` or `sell`), string `price` and `size` |
| `ticker` | String `price` |
| `gap` | `reason` of `disconnect`, `sequence`, `checksum`, `stale`, `overflow` or `malformed` |

A batch commits atomically. Receipt time is nondecreasing across a stream.
Venue time is nondecreasing within each event kind until a gap resets the
venue clock checks. Gap records use the receipt clock. Books represent complete
normalized top-of-book ladders and must satisfy the configured depth limit.
Prices and sizes are positive exact decimals with up to 18 digits on each side of the decimal point. Preserve wire-level diff and
snapshot handling in the future adapter before it emits a normalized book.

`GET /api/markets/recordings/{venue}/{instrument}` returns up to 50 records in
append order, with receive time, venue time, time basis, UTC hour start
(`window_ms`) and a `cursor`. Use `?after=<cursor>` for incremental reads.
`next_after` is populated when another page is available. To poll after the
last page, keep the last event’s cursor. A 409 means the cursor is unavailable. Restart replay without the cursor and clear any retained book. A client must also clear its book at a gap.
Replay applies the current depth limit to stored books and computes book
statistics from the levels it returns.
The endpoint serves historical observations independently of current quotes
and is disabled in mock mode.

The local SQLite archive indexes stream and UTC window, caps each import at
256 KiB and each record at 32 KiB, and prunes the oldest retained payloads
when a stream exceeds its byte budget. Age is enforced at read time and old
rows are pruned on import. The budget counts NDJSON payload bytes and does
not include database pages, journal space or the high-water file allocation.
Use a filesystem quota where a physical disk limit is required.

### Adding a streaming venue

1. Verify the public host, instrument IDs, channel schemas, and documented
   snapshot, diff and validation rules against the venue's API documentation.
2. Bound frame and message sizes, request and subscription rates, and the
   queue. Treat an overflow, stale stream, sequence break or checksum mismatch
   as a gap. Emit a fresh validated snapshot before resuming the book.
3. Confirm timestamp units and aggressor-side semantics. Leave missing venue
   times and sides empty and preserve the receipt clock for every event.
4. Test wire messages, reconnects, heartbeats, shutdown, and terminal 429/451
   failures with a localhost-only fixture. Keep real collection disabled by
   default and publish connection health independently of replay.

### Captured ETH-USDC pool

In real feeds mode, set `GLITCH_MARKET_REPLAY_FILE=market-replay.json` to
load a capture from the feeds archive root at startup. Compose passes this
setting through and uses `/var/lib/glitch/real` as the real archive root.
Leave the setting empty to disable replay. By default, feeds reads the capture
once at startup. Replay can coexist with configured live spot pairs and
registry markets.

Set `GLITCH_MARKET_REPLAY_RELOAD=true` to check for replacement files every
60 seconds. This requires a valid capture at startup in real feeds mode.
Write the complete capture to a separate file in the same archive directory,
then atomically rename it to `market-replay.json`. In-place edits do not
trigger a reload. Feeds validates the replacement before switching all
market endpoints to it. Missing or invalid files leave the last accepted
capture in service with its original source timestamps and freshness rules.
The refresh reads local files only. Operators still run the collector and
choose which capture to install.

The JSON object contains `chain_id` (1), `contract`
(`0xb4e16d0168e52d35cacd2c6185b44281ec28c9dc`) and `snapshots`. Each
snapshot contains `block_number`, `block_hash`, `block_timestamp_ms`
(the block's UTC timestamp in milliseconds), and `get_reserves_result`
(the raw, block-pinned ABI hex result with USDC reserve, WETH reserve,
and the pool's last-update clock, in that order). Provide at most 8 MiB
and 10,000 observations in strictly increasing block and time order.
The latest observation must be within 24 hours at startup. Up to one
additional hour of earlier blocks can support the 24-hour volume boundary. The fixed filename
must resolve to a regular, non-symlink file under the archive root.
The server validates format and declared pool identity. The operator
supplies independently verified block and reserve provenance.

`ETH-USDC/captured-pool` exposes the reserve ladder at the newest block.
The quote window ends at that block and uses the last observation in
each UTC minute, leaving minutes without observations empty. Depth uses
the same block's reserve ratio and pre-fee marginal prices. Quotes use
atomic reserve math with a 30 bps input fee and exclude gas. Stale
observations remain visible and are excluded from the current ranking.
### Collecting a bounded pool capture

Run the read-only collector explicitly with an operator-configured public
Ethereum RPC that supports canonical block-hash calls and block-hash log
filters. For example, with `FIRST_BLOCK` set to the decimal height of a
recent block chosen by the operator:

```sh
glitch-feeds evm-amm-capture rpc.toml "$FIRST_BLOCK" 16 > market-replay.next.json
```

Use the existing [RPC configuration format](data-feeds.md), with
`chain_id = 1` and the primary pool contract in `contracts`. Add
`--secondary` and allowlist both pool addresses to collect both at the same
blocks. Each run accepts 1–16 consecutive blocks. It validates links,
requests reserves and Swap logs by hash, and checks the ending block again
before emitting the replay JSON. RPC failures, including rate limits, fail
the run. A successful response relies on the configured provider for
canonicality and log completeness.

After a successful run, install the output as `market-replay.json` in the
feeds archive using the atomic replacement above. Restart feeds if reload
is disabled. Keep the staging output separate from the current capture so
a failed run leaves the served file intact.
A single batch supplies recent quotes, reserve depth and sampled trades.
Candle and 24-hour volume coverage still depend on the complete block
ranges described below. The command performs no automatic collection or
installation.

### Assembling longer pool captures

Keep each successful collector batch as a separate JSON file. Combine
them offline before installing a longer replay file:

```sh
glitch-feeds evm-amm-assemble batches/*.json > market-replay.next.json
```

The assembler accepts 1–1,024 regular files in any order, up to 8 MiB per
file and 16 MiB total. It sorts each pool by block number and deduplicates
identical observations. Conflicting overlaps, contradictory parent links
at adjacent heights, mismatched pool identities, and captures that fail
replay validation produce no JSON. Gaps remain gaps. A secondary pool
must cover the primary's blocks within each two-pool batch. Primary-only
batches contribute only primary observations.

The resulting file must fit the normal 8 MiB replay limit, including its
trailing newline, with at most 10,000 observations per pool. After a
successful assembly, install the staged file using the same replacement procedure.
Use consecutive batches with complete swap logs for candles and 24-hour
volume. For example, at a constant 12-second block cadence, a 24-hour
volume window needs 7,201 linked blocks including its starting boundary.
Busy windows may exceed the replay size limit. Assembly neither contacts
the provider nor certifies the canonicality or completeness of its reports.

### Comparing two captured pools

Optionally add a `secondary` object to the existing capture with
`contract: "0x397ff1542f962076d0bfe58ea045ffa2d347aca0"` and its own
`snapshots`. The top-level `chain_id: 1` applies to both pools. Both use
USDC as token 0, WETH as token 1 and a 30 bps input fee. The complete file
still has an 8 MiB limit, with up to 10,000 observations per pool. Shared
block numbers must agree on hash and time, and on parent hash if both
supply it. Load authenticated reserve and swap observations independently
for each contract. Omitting `secondary` preserves the single-pool capture.

The second pool appears at `ETH-USDC/captured-pool-secondary`. Both venues
use the same UTC minute grid ending at the newest captured block and keep
unobserved minutes empty. The newest block supplies the reserve-ratio
reference, with the primary pool chosen if timestamps tie. Only current
two-sided quotes from that exact block are ranked. Depth shows each pool's
own latest snapshot and source time against the shared reference. The
comparison includes the reference and depth block hashes.

### Captured pool swap events

Each snapshot can optionally include `swap_logs`. Supply the pool's Swap
events from that exact block hash, filtered by contract and event
signature and excluding removed logs. The operator verifies the source,
block and pool binding before capture. Each entry contains the
block-global `log_index` as a JSON integer and the event's raw `data` as
a `0x`-prefixed ABI hex string. The four words are USDC in, WETH in, USDC
out and WETH out, in that order. Omit the field for an unsampled block
or use an empty array for a sampled block with no swap events. Each
block accepts at most 256 logs. Duplicate indices or invalid data
reject the capture at startup.

The venue's `trades` endpoint serves the newest 50 usable swaps in block
and log order. Price is observed USDC per WETH, rounded half-even to
eight decimal places. Size is WETH in base units. The API leaves out
events without a single-direction WETH/USDC exchange and reports them
in `omitted_swaps`, along with prices below display precision that round
to zero. `truncated` indicates that the row cap removed older trades.
Trade timestamps are block timestamps. Freshness follows the newest
usable trade, or the latest sampled block if there are no usable trades.
`latest_sampled_block_time_ms` identifies that block separately.
`coverage: "sampled_blocks"` indicates that gaps may exist. Reserve-only
captures still report `not_supported` for trades.

### Captured pool candles

Include an optional `parent_hash` in each snapshot to establish block
continuity. It uses the same hex format as `block_hash`. Supply verified
hashes, timestamps and the full set of pool Swap logs for each block inside
the bucket. The server verifies format and linkage within the capture.
The operator verifies canonical-chain provenance and log completeness.

A 5m, 15m, 1h or 4h UTC candle requires a block strictly before the bucket,
every block inside it, and the first block at or after its end. These blocks
must be consecutive by number and linked by hash. Each block inside the
bucket needs a `swap_logs` array. Use an empty array for a block without
swaps. Any omitted swap invalidates the candle. A bucket without usable
trades has no OHLC or volume row. Missing or partial buckets are explicitly
`missing`, and captures without linkage or swap evidence are
`not_supported` for candles.

OHLC follows block and log order using the decoded swap prices. Volume sums
the observed base sizes. The row source time is the last swap's block time.
The response is stale when its latest candle predates the latest completed
UTC bucket. Capture loading and retention are shared with the reserve routes.

### Captured pool 24-hour volume

The stats route reports WETH volume for the trailing 24 hours ending at
the latest captured block. It sums the base amount of each validated buy
and sell exactly once. The lower boundary is exclusive and the ending block
is included. The server requires a block at or before the lower boundary
that connects by consecutive block number and parent hash to the ending
block. Every block inside the window must have complete usable swap logs.
An empty log array contributes zero. A missing block, broken hash link,
unsampled block or omitted swap makes the volume `missing`, without a
value or source time. Captures without swap or parent-hash evidence
remain `not_supported` for stats.

The volume source time is the ending block time, including when that block
has no swaps. The value becomes stale after two minutes. The capture is
validated and the volume is computed once at startup. The other market
stats remain unsupported.
