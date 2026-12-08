import assert from "node:assert/strict"
import { test } from "node:test"
import { getCatalog, getMarketData, marketEndpoint, marketRoute, validBook, validCandles } from "../src/markets/api.ts"
import { latestQuote, limitPlot, quoteSpread, rollingAverage, summarizeBook } from "../src/markets/model.ts"

test("market direct links are bounded to catalog, pair and optional venue", () => {
  assert.deepEqual(marketRoute("/data/markets"), {})
  assert.deepEqual(marketRoute("/data/markets/ETH-USDC/pool.v1"), { pair: "ETH-USDC", venue: "pool.v1" })
  for (const tail of ["ETH/pool/extra", "ETH/%2e%2e", "/venue", "../venue", "a".repeat(129)]) {
    assert.equal(marketRoute(`/data/markets/${tail}`), undefined)
  }
  assert.equal(marketEndpoint("ETH-USDC", "pool.v1"), "/api/markets/ETH-USDC/venues/pool.v1")
})

test("market client handles unsupported, stale and malformed wire responses", async t => {
  const cases = [
    { mock: true, pairs: [{ id: "ETH-USDC", label: "ETH/USDC", base: "ETH", quote: "USDC", venues: [
      { id: "book", name: "Book", kind: "clob" }, { id: "pool", name: "Pool", kind: "amm" },
      { id: "private", name: "Private pool", kind: "pamm" },
    ] }] },
    { mock: true, status: "not_supported", source_time_ms: null, data: null },
    { mock: true, status: "stale", source_time_ms: 99, data: { bids: [], asks: [] } },
    { mock: true, status: "ok", source_time_ms: 100, data: { bids: [{ price: 99, size: null }], asks: [] } },
  ]
  t.mock.method(globalThis, "fetch", async () => Response.json(cases.shift()))
  const signal = new AbortController().signal
  assert.equal((await getCatalog("/api/markets", signal)).pairs[0].venues[2].kind, "pamm")
  const read = () => getMarketData("/api/markets/ETH-USDC/venues/book/book", signal, validBook)
  assert.equal((await read()).status, "not_supported")
  assert.equal((await read()).status, "stale")
  await assert.rejects(read, /Invalid market data response/)
})

test("grouping preserves displayed side and raw mid and accumulates size", () => {
  const result = summarizeBook({
    bids: [{ price: 10.1, size: 2 }, { price: 10.2, size: 1 }],
    asks: [{ price: 10.6, size: 1 }, { price: 11.1, size: 2 }],
  }, 0.5)
  assert.deepEqual(result.bids, [{ price: 10, size: 3, cumulative: 3 }])
  assert.deepEqual(result.asks, [{ price: 11, size: 1, cumulative: 1 }, { price: 11.5, size: 2, cumulative: 3 }])
  assert.ok(result.mid !== null && Math.abs(result.mid - 10.4) < 1e-12)
  assert.equal(result.imbalance, 0.5)
  assert.equal(summarizeBook({ bids: [], asks: result.asks }, null).mid, null)
})

test("moving averages stay missing across candle gaps", () => {
  const candles = [0, 300, 900, 1200].map((open_time_ms, i) => ({
    open_time_ms, source_time_ms: open_time_ms + 300, open: i + 1, high: i + 1, low: i + 1, close: i + 1, volume: null,
  }))
  assert.ok(validCandles(candles))
  assert.deepEqual(rollingAverage(candles, 2, 300), [null, 1.5, null, 3.5])
})

test("rankings use only the newest quote and plot reduction keeps gaps and extrema", () => {
  const quote = { status: "ok", source_time_ms: 10, bid: 99, ask: 101, bid_bps: -2, ask_bps: 3 } as const
  const missing = { ...quote, status: "missing", source_time_ms: 11 } as const
  assert.equal(quoteSpread(latestQuote([missing, quote])), null)
  assert.equal(quoteSpread(quote), 5)
  assert.deepEqual(limitPlot([[0, 1], [1, 9], [2, 3], null, [4, 8], [5, 1]], 2), [[0, 1], [1, 9], null])
})
