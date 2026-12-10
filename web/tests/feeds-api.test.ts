import assert from "node:assert/strict"
import test from "node:test"

import { createFeedsClient } from "../src/lib/feeds-api.ts"

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } })

test("requests archive coverage and submits a backfill using same-origin paths", async () => {
  const calls: [string, RequestInit | undefined][] = []
  const fetcher: typeof fetch = async (input, init) => {
    calls.push([String(input), init])
    return init?.method === "POST" ? json({ job_id: 7 }, 202) : json({ datasets: [] })
  }
  const client = createFeedsClient(fetcher)
  assert.deepEqual(await client.list("2026-09"), { datasets: [], mock: false, rangeStart: null, rangeEnd: null, presets: [] })
  assert.deepEqual(await client.sync("hl-btc-1h", "2026-09"), { job_id: 7 })
  assert.deepEqual(calls, [
    ["/api/datasets?period=2026-09", { redirect: "error", cache: "no-store" }],
    ["/api/backfills", {
      redirect: "error",
      cache: "no-store",
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: '{"dataset_id":"hl-btc-1h","period":"2026-09"}',
    }],
  ])
  await assert.rejects(client.sync("..", "2026-09"), /Invalid feed ID/)
  assert.equal(calls.length, 2)
})

test("a missing API route stays an error and does not change later requests", async () => {
  const calls: string[] = []
  const client = createFeedsClient(async (input) => {
    calls.push(String(input))
    return calls.length === 1 ? json({ error: "unknown route" }, 404) : json({ datasets: [] })
  })
  await assert.rejects(client.list("2026-11"), /unknown route/)
  assert.deepEqual(await client.list("2026-11"), { datasets: [], mock: false, rangeStart: null, rangeEnd: null, presets: [] })
  assert.equal(calls.length, 2)
})

test("job and detail route failures remain visible in API mode", async () => {
  const calls: string[] = []
  const client = createFeedsClient(async (input) => {
    calls.push(String(input))
    switch (String(input)) {
      case "/api/datasets?period=2026-11": return json({ datasets: [] })
      case "/api/jobs": return json({ jobs: [] })
      case "/api/jobs/3/cancel": return json({ error: "unknown route" }, 404)
      case "/api/health": return json({ error: "health unavailable" }, 503)
      case "/api/datasets/missing?period=2026-11": return json({ error: "unknown feed" }, 404)
      default: return json({ error: "feed has no fetcher" }, 409)
    }
  })
  await client.list("2026-11")
  assert.match((await client.jobs()).cancelDisabledReason!, /unavailable/)
  await assert.rejects(client.cancel(3), /unknown route/)
  await assert.rejects(client.health(), /health unavailable/)
  await assert.rejects(client.detail("missing", "2026-11"), /unknown feed/)
  await assert.rejects(client.sync("missing", "2026-11"), /feed has no fetcher/)
  assert.deepEqual(calls, [
    "/api/datasets?period=2026-11", "/api/jobs", "/api/jobs/3/cancel", "/api/health",
    "/api/datasets/missing?period=2026-11", "/api/backfills",
  ])
})

test("invalid responses and a network or server error surface as errors", async () => {
  const responses = [
    () => json({ error: "archive unavailable" }, 500),
    () => new Response("<html></html>", { status: 200 }),
    () => json({ unexpected: [] }),
    () => json({ datasets: [{ feed: null }] }),
    () => { throw new Error("offline") },
  ]
  for (const [index, response] of responses.entries()) {
    const client = createFeedsClient(async () => response())
    await assert.rejects(client.list("2026-11"), [
      /archive unavailable/, /invalid JSON/i, /invalid datasets/i, /invalid datasets/i, /offline/,
    ][index])
  }
})

test("sends inclusive UTC ranges to the API and reads backend mock metadata", async () => {
  const period = "2024-02-28..2024-02-29"
  const calls: string[] = []
  const client = createFeedsClient(async (input, init) => {
    calls.push(String(input))
    if (init?.method === "POST") {
      assert.deepEqual(JSON.parse(String(init.body)), { dataset_id: "cb-btc-1h", period })
      return json({ job_id: 3 }, 202)
    }
    return json({ datasets: [], mock: true, range_start: "2024-01-01", range_end: "2026-12-08", presets: [{ label: "Since inception", from: "2024-01-01" }] })
  })
  assert.deepEqual(await client.list(period), { datasets: [], mock: true, rangeStart: "2024-01-01", rangeEnd: "2026-12-08", presets: [{ label: "Since inception", from: "2024-01-01" }] })
  assert.deepEqual(await client.sync("cb-btc-1h", period), { job_id: 3 })
  assert.deepEqual(calls, [`/api/datasets?period=${period}`, "/api/backfills"])
})

test("accepts a stale feed reported by the API", async () => {
  const feed = {
    feed: {
      id: "cb-btc-1h", venue: "coinbase", instrument: "BTC-USD",
      source: "coinbase-exchange", dataset: "candles", start: "2020-01-01",
      interval_minutes: 60, fetcher: "coinbase_candles",
    },
    dataset_id: "cb-btc-1h", period: "2026-12", status: "stale", follow_state: "not following", live_eligible: false,
  }
  const client = createFeedsClient(async () => json({ datasets: [feed] }))
  assert.deepEqual(await client.list("2026-12"), { datasets: [feed], mock: false, rangeStart: null, rangeEnd: null, presets: [] })
})

test("uses measured history and rejects invalid chart samples", async () => {
  const valid = [{ at_ms: 60_000, ingest_latency_ms: 2000, data_age_seconds: 2 },
    { at_ms: 120_000, ingest_latency_ms: null, data_age_seconds: 62 }]
  const detail = {
    feed: { id: "base", venue: "spot", instrument: "BTC", source: "fixture",
      dataset: "candles", start: "2024-02-01", interval_minutes: 1, fetcher: null },
    dataset_id: "base", period: "2024-02", status: "partial", follow_state: "n/a", live_eligible: false,
    jobs: [],
  }
  const clientFor = (history: unknown) => createFeedsClient(async () => json({ ...detail, history }))
  assert.deepEqual((await clientFor(valid).detail("base", "2024-02")).history, valid)
  for (const invalid of [null, [...valid].reverse(), [{ ...valid[0], at_ms: 1e17 }],
    [{ ...valid[0], ingest_latency_ms: -1 }], [{ ...valid[0], data_age_seconds: "2" }]]) {
    await assert.rejects(clientFor(invalid).detail("base", "2024-02"), /invalid feed history/)
  }
})

test("accepts quarantine reason text and rejects malformed detail reasons", async () => {
  const detail = {
    feed: { id: "base", venue: "spot", instrument: "BTC", source: "fixture",
      dataset: "candles", start: "2024-02-01", interval_minutes: 1, fetcher: null },
    dataset_id: "base", period: "2024-02", status: "failed", follow_state: "n/a", live_eligible: false,
    jobs: [],
  }
  const clientFor = (quarantine_reasons: unknown) =>
    createFeedsClient(async () => json({ ...detail, quarantine_reasons }))
  const reasons = ["Invalid timestamp"]
  assert.deepEqual((await clientFor(reasons).detail("base", "2024-02")).quarantine_reasons, reasons)
  assert.equal((await clientFor(undefined).detail("base", "2024-02")).quarantine_reasons, undefined)
  for (const invalid of [null, "<img>", [{ reason: "Invalid timestamp" }]]) {
    await assert.rejects(clientFor(invalid).detail("base", "2024-02"), /invalid quarantine reasons/)
  }
})

test("reads connector terms and submits the accepted version with feed creation", async () => {
  const connector = {
    kind: "binance_klines", label: "Binance Spot", endpoint: "https://data.binance.vision",
    terms_notice: { version: "binance-vision-v1", text: "Review the dataset terms.", url: "https://example.test/terms" },
    params_schema: { properties: {
      id: { pattern: "^user-" }, instrument: { pattern: "^[A-Z0-9]{2,32}$" },
      interval_minutes: { enum: [60] }, start: { minimum_date: "2017-08-18" },
    } },
  }
  const input = {
    id: "user-spot", connector: connector.kind, instrument: "ETHUSDT",
    interval_minutes: 60, start: "2025-01-31", terms_acceptance: connector.terms_notice.version,
  }
  const client = createFeedsClient(async (path, request) => {
    if (path === "/api/connectors") return json({ connectors: [connector] })
    assert.equal(path, "/api/feeds")
    assert.equal(request?.method, "POST")
    assert.equal(request?.body, JSON.stringify(input))
    return json({ created: true }, 201)
  })
  assert.deepEqual(await client.connectors(), [connector])
  await client.create(input)
})

test("cancels queued and running jobs through the same-origin API and surfaces conflicts", async () => {
  const calls: [string, RequestInit | undefined][] = []
  const client = createFeedsClient(async (input, init) => {
    calls.push([String(input), init])
    switch (String(input)) {
      case "/api/jobs": return json({ jobs: [], cancel_queued: true, cancel_running: true })
      case "/api/jobs/7/cancel": return json({ cancelled: true })
      case "/api/jobs/9/cancel": return json({ cancel_requested: true }, 202)
      default: return json({ error: "job has already finished" }, 409)
    }
  })
  assert.equal((await client.jobs()).cancelDisabledReason, null)
  assert.equal((await client.jobs()).cancelRunning, true)
  assert.equal(await client.cancel(7), "cancelled")
  assert.deepEqual(calls[2], ["/api/jobs/7/cancel", { redirect: "error", cache: "no-store", method: "POST" }])
  assert.equal(await client.cancel(9), "requested")
  await assert.rejects(client.cancel(8), /job has already finished/)
  await assert.rejects(client.cancel(-1), /Invalid job ID/)
  assert.equal(calls.length, 5)
})

test("uses the backend mock flag for feed and job pages", async () => {
  const request = (async (path: string) => Response.json(
    path === "/api/jobs" ? { jobs: [], mock: true } : { datasets: [], mock: true },
  )) as typeof fetch
  const client = createFeedsClient(request)
  assert.equal((await client.list("2026-09")).mock, true)
  assert.equal((await client.jobs()).mock, true)
})

test("uses backend mock status and keeps endpoint testing separate from creation", async () => {
  const definition = {
    id: "user-rest", connector: "rest_candles",
    instrument: "ETH/USD",
    interval_minutes: 1440, start: "2024-02-28",
    endpoint: "https://provider.example.net",
    rest_settings: {
      path_template: "/candles/{symbol}?i={interval}&from={start_ms}&to={end_ms}",
      rows: "", time: "/0", open: "/1", high: "/2", low: "/3", close: "/4", volume: "/5",
      pagination: "none" as const,
    },
  }
  const sample = [{ close: "101", volume_usd: "404" }]
  const calls: string[] = []
  const client = createFeedsClient(async (path, request) => {
    calls.push(String(path))
    if (path === "/api/datasets?period=2024-02") return json({ datasets: [], mock: true })
    if (path === "/api/connectors/test") {
      assert.equal(request?.method, "POST")
      assert.equal(request?.body, JSON.stringify(definition))
      return json({ rows: sample, mock: true })
    }
    assert.equal(path, "/api/feeds/user-rest")
    assert.equal(request?.method, "PATCH")
    assert.deepEqual(JSON.parse(String(request?.body)), { endpoint: definition.endpoint, auth_ref: "GLITCH_FEED_AUTH", rest_settings: definition.rest_settings })
    return json({ updated: true, mock: true })
  })
  assert.equal((await client.list("2024-02")).mock, true)
  assert.deepEqual(await client.testEndpoint(definition), sample)
  await client.setSource(definition.id, { endpoint: definition.endpoint, auth_ref: "GLITCH_FEED_AUTH", rest_settings: definition.rest_settings })
  assert.deepEqual(calls, ["/api/datasets?period=2024-02", "/api/connectors/test", "/api/feeds/user-rest"])
  await assert.rejects(createFeedsClient(async () => json({ rows: sample })).testEndpoint(definition), /invalid mock sample/)
})

test("loads live feeds without a historical period", async () => {
  const client = createFeedsClient(async path => {
    assert.equal(path, "/api/feeds")
    return json({ feeds: [], mock: true })
  })
  assert.deepEqual(await client.live(), { feeds: [], mock: true })
})

test("submits a feed batch in one request and surfaces registry conflicts", async () => {
  const feeds = [
    { id: "user-coinbase-1", connector: "coinbase_candles", instrument: "BTC-USD", interval_minutes: 1, start: "2024-01-01" },
    { id: "user-coinbase-2", connector: "coinbase_candles", instrument: "ETH-USD", interval_minutes: 60, start: "2024-01-01" },
  ]
  let requests = 0
  const client = createFeedsClient(async (input, init) => {
    requests += 1
    assert.equal(String(input), "/api/feeds")
    assert.equal(init?.method, "POST")
    assert.deepEqual(JSON.parse(String(init?.body)), { feeds })
    return json({ error: "feed ID already used" }, 409)
  })
  await assert.rejects(client.createBatch(feeds), /feed ID already used/)
  assert.equal(requests, 1)
})

test("labels and removes an archive entry through the datasets resource", async () => {
  const calls: [string, string | undefined, BodyInit | null | undefined][] = []
  const client = createFeedsClient(async (input, init) => {
    calls.push([String(input), init?.method, init?.body])
    return json(init?.method === "PATCH" ? { label: "February source" } : { removed: true })
  })
  await client.labelDataset("cb-btc-1h", "February source")
  await client.removeDataset("cb-btc-1h")
  assert.deepEqual(calls, [
    ["/api/datasets/cb-btc-1h", "PATCH", '{"label":"February source"}'],
    ["/api/datasets/cb-btc-1h", "DELETE", undefined],
  ])
})

test("validates REST settings and keep-fresh connector schemas", async () => {
  const base = {
    endpoint: "https://example.test", terms_notice: null,
  }
  const properties = {
    id: { pattern: "^user-" }, instrument: { enum: ["BTC"] },
    interval_minutes: { enum: [60] }, start: { minimum_date: "2024-01-01" },
  }
  const candle = {
    ...base, kind: "hyperliquid_candles", label: "Hyperliquid candles",
    params_schema: { properties: { ...properties, keep_fresh: { type: "boolean" } } },
  }
  const field = { default: "/value" }
  const rest = {
    ...base, kind: "rest_candles", label: "Generic REST candles",
    params_schema: { properties: { ...properties, rest_settings: { properties: {
      path_template: field, rows: field, time: field, open: field, high: field,
      low: field, close: field, volume: field, pagination: { default: "none" },
    } } } },
  }
  const clientFor = (connectors: unknown[]) => createFeedsClient(async () => json({ connectors }))
  assert.deepEqual(await clientFor([rest, candle]).connectors(), [rest, candle])
  await assert.rejects(clientFor([{
    ...candle, params_schema: { properties: { ...properties, keep_fresh: { type: "string" } } },
  }]).connectors(), /invalid connectors/i)
  await assert.rejects(clientFor([{
    ...rest, params_schema: { properties: { ...properties, rest_settings: { properties: {} } } },
  }]).connectors(), /invalid connectors/i)
})
