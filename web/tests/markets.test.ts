import assert from "node:assert/strict"
import { test } from "node:test"
import { getCatalog, marketEndpoint, marketRoute, parseCandles, readBook, readDepth, readLadder, readQuotes } from "../src/markets/api.ts"
import { groupBook, latestQuote, limitPlot, rollingAverage } from "../src/markets/model.ts"

test("market direct links are bounded to catalog, pair and optional venue", () => {
  assert.deepEqual(marketRoute("/markets"), {})
  assert.deepEqual(marketRoute("/markets/ETH-USDC/pool.v1"), { pair: "ETH-USDC", venue: "pool.v1" })
  assert.equal(marketRoute("/markets/news"), undefined)
  assert.equal(marketRoute("/markets/companies"), undefined)
  for (const tail of ["ETH/pool/extra", "ETH/%2e%2e", "/venue", "../venue", "a".repeat(129)]) {
    assert.equal(marketRoute(`/markets/${tail}`), undefined)
  }
  assert.equal(marketEndpoint("ETH-USDC", "pool.v1"), "/api/markets/ETH-USDC/venues/pool.v1")
})

test("market client decodes decimal strings and handles unsupported, stale and malformed wire responses", async t => {
  const cases = [
    { mock: true, markets: [{ pair: "ETH-USDC", base: "ETH", quote: "USDC", venues: [
      { id: "pool", kind: "pamm", symbol: "ETH-USDC", instrument: "spot", native_quote_currency: "USDC" },
    ] }] },
    { mock: true, status: "not_supported" },
    { mock: true, status: "stale", source_time_ms: 99, mid: "100", imbalance: "0",
      bids: [{ price: "99", size: "1" }], asks: [{ price: "101", size: "1" }] },
    { mock: true, status: "ok", source_time_ms: 100, mid: "100", imbalance: "0",
      bids: [{ price: "99", size: null }], asks: [] },
  ]
  t.mock.method(globalThis, "fetch", async () => Response.json(cases.shift()))
  const signal = new AbortController().signal
  assert.equal((await getCatalog("/api/markets", signal)).pairs[0].venues[0].kind, "pamm")
  const read = () => readBook("/api/markets/ETH-USDC/venues/pool/book", signal)
  assert.equal((await read()).status, "not_supported")
  const stale = await read()
  assert.equal(stale.status, "stale")
  assert.equal(stale.data?.mid, 100)
  assert.equal(stale.data?.bids[0].price, 99)
  await assert.rejects(read, /Invalid market data response/)
})

test("grouping rounds price outward and accumulates size", () => {
  const result = groupBook({
    bids: [{ price: 10.1, size: 2 }, { price: 10.2, size: 1 }],
    asks: [{ price: 10.6, size: 1 }, { price: 11.1, size: 2 }],
  }, 0.5)
  assert.deepEqual(result.bids, [{ price: 10, size: 3, cumulative: 3 }])
  assert.deepEqual(result.asks, [{ price: 11, size: 1, cumulative: 1 }, { price: 11.5, size: 2, cumulative: 3 }])
})

test("moving averages stay missing across candle gaps", () => {
  const candles = [0, 300, 900, 1200].map((start_ms, i) => ({
    start_ms, source_time_ms: start_ms + 270, open: String(i + 1), high: String(i + 1), low: String(i + 1),
    close: String(i + 1), volume: null, status: "ok",
  }))
  assert.deepEqual(rollingAverage(parseCandles({ candles }), 2, 300), [null, 1.5, null, 3.5])
})

test("quotes retain independent side states and the server's bps ranking", async t => {
  const first = { sample_time_ms: 10, source_time_ms: 9, bid: { status: "ok", price: "99" }, ask: { status: "ok", price: "101" } }
  const short = { sample_time_ms: 20, source_time_ms: 19, bid: { status: "ok", price: "99" }, ask: { status: "insufficient_depth" } }
  t.mock.method(globalThis, "fetch", async () => Response.json({
    mock: true, reference_mid: { price: "100", status: "ok", venue: "base", source_time_ms: 20 },
    venues: [
      { venue: "short", fee: { kind: "assumed_quote_currency_taker_fee", label: "Mock", bps: "3.5" }, points: [short, first] },
      { venue: "base", fee: { kind: "assumed_pool_input_fee", label: "Mock pool fee · 30 bps", bps: "30" }, points: [first] },
      { venue: "pool", fee: { label: "Exact-base quote history unavailable" }, points: [
        { sample_time_ms: 20, bid: { status: "not_supported" }, ask: { status: "not_supported" } },
      ] },
    ],
    ranking: [{ venue: "base", source_time_ms: 20, bid_bps: "-2", ask_bps: "3", spread_bps: "4.999999" }],
  }))
  const result = await readQuotes("/api/markets/ETH-USDC/quotes?size=0.1&window=5m", new AbortController().signal)
  assert.deepEqual(latestQuote(result.data?.venues[0].samples ?? [])?.ask, { price: null, status: "insufficient_depth" })
  assert.equal(result.data?.ranking[0].spread_bps, 4.999999)
  assert.equal(result.data?.venues[0].fee_label, "Mock · 3.5 bps taker")
  assert.equal(result.data?.venues[1].fee_label, "Mock pool fee · 30 bps")
  assert.equal(result.data?.venues[2].samples[0].source_time_ms, null)
  assert.equal(result.data?.venues[2].samples[0].ask.status, "not_supported")
  assert.deepEqual(limitPlot([[0, 1], [1, 9], [2, 3], null, [4, 8], [5, 1]], 2), [[0, 1], [1, 9], null, [4, 8], [5, 1]])
})

test("pool ladders retain one-sided block observations and failed exact inputs", async t => {
  const blockTime = 1735689600000
  t.mock.method(globalThis, "fetch", async () => Response.json({
    mock: true, status: "stale", source_time_ms: blockTime, block: "0x1500000",
    fee: { label: "Mock pool fee included" },
    quotes: [{
      size: "0.098000000000000001", source_time_ms: blockTime, quoter_gas_units: "0x14050",
      bid: { status: "missing" }, ask: { status: "ok", price: "2551.02040816" },
    }],
    failures: [{
      token_in: "0xc02aaa39b223fe8d0a0e5c4f27ead9083c756cc2", amount_in_atomic: "5000000000000000000",
      source_time_ms: blockTime, reason: "reverted",
    }],
  }))
  const result = await readLadder("/api/markets/ETH-USDC/venues/mock-pamm-b/book", new AbortController().signal)
  assert.equal(result.status, "stale")
  assert.equal(result.source_time_ms, blockTime)
  assert.equal(result.data?.block, "0x1500000")
  assert.equal(result.data?.reserves, null)
  assert.equal(result.data?.feeLabel, "Mock pool fee included")
  assert.deepEqual(result.data?.quotes[0], {
    size: "0.098000000000000001", source_time_ms: blockTime, gasUnits: "82000",
    bid: { status: "missing", price: null }, ask: { status: "ok", price: 2551.02040816 },
  })
  assert.equal(result.data?.failures[0].amountInAtomic, "5000000000000000000")
  assert.equal(result.data?.failures[0].reason, "reverted")
  assert.equal(result.data?.failures[0].source_time_ms, blockTime)
})

test("constant-product ladders read positive reserves from the existing payload", async t => {
  const snapshot = { mock: true, curve: "constant_product", base_reserve: "1000",
    quote_reserve: "2500100", source_time_ms: 1735689600000, quotes: [] }
  const route = "/api/markets/ETH-USDC/venues/mock-amm/book"
  const signal = new AbortController().signal
  const fetch = t.mock.method(globalThis, "fetch", async () => Response.json(snapshot))
  assert.deepEqual((await readLadder(route, signal)).data?.reserves, { base: 1000, quote: 2500100 })
  fetch.mock.mockImplementation(async () => Response.json({ ...snapshot, quote_reserve: "0" }))
  await assert.rejects(readLadder(route, signal), /Invalid market data response/)
})

test("catalog accepts explicit classes and rejects unknown classes", async t => {
  const market = { pair: "xyz-GOLD-USD", base: "GOLD", quote: "USD", class: "rwa", venues: [{
    id: "hyperliquid", kind: "clob", symbol: "xyz:GOLD", instrument: "perpetual", native_quote_currency: "USD",
    archives: ["hl-xyz-gold-1h"],
  }] }
  const cases = [market, { ...market, class: "other" }]
  t.mock.method(globalThis, "fetch", async () => Response.json({ mock: false, markets: [cases.shift()] }))
  const read = () => getCatalog("/api/markets", new AbortController().signal)
  const [pair] = (await read()).pairs
  assert.equal(pair.class, "rwa")
  assert.deepEqual(pair.venues[0].archives, ["hl-xyz-gold-1h"])
  await assert.rejects(read, /Invalid market data response/)
})

test("captured depth retains stale evidence and decimal reserves below display precision", async t => {
  const blockTime = 1735689600000
  const responses = [
    {
      mock: false, captured: true,
      reference_mid: { price: "2.6E+3", venue: "captured-pool", source_time_ms: blockTime, status: "stale" },
      venues: [{ venue: "captured-pool", status: "stale", source_time_ms: blockTime,
        bids: [{ offset_bps: "-1E-7", cumulative_size: "0.01" }], asks: [] }],
    },
    {
      mock: false, status: "stale", source_time_ms: blockTime, block: "0x14",
      curve: "constant_product", base_reserve: "1E-18", quote_reserve: "0.000001", quotes: [],
    },
  ]
  t.mock.method(globalThis, "fetch", async () => Response.json(responses.shift()))
  const signal = new AbortController().signal
  const depth = await readDepth("/api/markets/ETH-USDC/depth", signal)
  assert.equal(depth.data?.captured, true)
  assert.equal(depth.data?.reference.status, "stale")
  assert.equal(depth.data?.venues[0].bids[0].offset_bps, -1e-7)
  const ladder = await readLadder("/api/markets/ETH-USDC/venues/captured-pool/book", signal)
  assert.equal(ladder.data?.reserves?.base, 1e-18)
})
