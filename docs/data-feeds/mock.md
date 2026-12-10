# Mock feed dashboard

Build the dashboard with `pnpm --dir ../glitch-web install --frozen-lockfile --ignore-scripts` and `pnpm --dir ../glitch-web run build`. Use a dedicated registry and archive root for mock sessions.

```sh
mkdir -p .feedback/mock-feeds
printf 'feeds = []\n' > .feedback/mock-registry.toml
cargo run --locked -p glitch-feeds -- serve .feedback/mock-registry.toml \
  .feedback/mock-feeds .feedback/mock-feeds/jobs.sqlite3 \
  127.0.0.1:8080 1 0 --web-dir ../glitch-web/dist --mock
```

Open `http://127.0.0.1:8080/feeds` and look for the **MOCK DATA** banner. Under **Add feed**, choose a connector, a UTC start date, and an interval. Choose **Test endpoint** to see a parsed sample before creating a feed. The sample uses the submitted settings and leaves the archive and job queue untouched.

- **Uniswap v3** accepts a pool address and a public HTTPS subgraph URL without credentials, secrets in the path, query parameters, or a fragment. Choose the daily interval. The parser reads [Uniswap v3 pool-day fields](https://raw.githubusercontent.com/Uniswap/v3-subgraph/main/src/v3/schema.graphql). OHLC is the price of token0 and volume is in USD. Edit the endpoint before queuing the first sync. A new endpoint after that requires a new feed ID so existing evidence retains its original source identity.
- **Generic REST candles** accepts a pair such as `ETH-USD` or `ETH/USD` and a 60- or 1440-minute interval. Enter a public HTTPS origin and a separate URL path template. Include `{symbol}`, `{interval}` (minutes), `{start_ms}` (inclusive), and `{end_ms}` (exclusive). For offset pagination include `{offset}` and `{limit}`. Offset requests start at zero and use pages of 50. A short page ends the fetch, and 16 requests is the maximum for a sync.

  Use JSON Pointers for the response array and each field relative to its row. Leave the rows pointer empty for a top-level array. For example, `/data/results` can select an array of rows and `/0` can select the timestamp in each array row. Times are Unix milliseconds. Price and volume fields accept decimal strings or JSON integers. Candle opens must be ordered, unique, UTC interval-aligned and inside the requested window. Volume is in base units.

  Mock mode generates the configured response shape, parses it, archives the pages and records coverage only for validated rows. Existing feeds without a mapping retain their original mock response shape. Keep credentials out of the endpoint and template.
- **Binance Spot** accepts a symbol such as `ETHUSDT`. The shared mock transport uses Binance-format ZIP archives and checksum responses for historical days, with REST klines for unpublished recent days. Test endpoint parses one mock REST kline in memory.
- **Hyperliquid perpetual candles** offers the collector’s declared markets and intervals from one minute to one day. Test endpoint parses one synthetic candle in memory. Backfill archives provider-format candle snapshots with validation manifests and records coverage for closed buckets. It uses the fixed endpoint as a source label in mock mode.
- **Hyperliquid perpetual funding** offers hourly funding for the same declared markets. Test endpoint shows the observation timestamp and exact decimal rate. Backfill archives provider-format funding history and records validated hourly coverage in the separate funding dataset.
- **Coinbase Exchange** uses the existing candle parser and page archive.

Open **Archive** to choose a UTC month or inclusive date range, then select **Backfill** on the series. Use **Jobs** to track, cancel or retry backfills. Open a feed’s details under **Feeds** to disable or remove it. Removal keeps archive evidence and job history. These mock payloads are deterministic examples. They do not establish that a real provider lists a symbol or indexes a pool. The mock server makes no provider requests, marks its archive root, and stores its SQLite registry within that root.
