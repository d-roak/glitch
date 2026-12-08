import assert from "node:assert/strict"
import test from "node:test"

import { createFeedsClient } from "../src/lib/feeds-api.ts"

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } })

test("requests coverage and submits the actual sync request shape using same-origin paths", async () => {
  const calls: [string, RequestInit | undefined][] = []
  const fetcher: typeof fetch = async (input, init) => {
    calls.push([String(input), init])
    return init?.method === "POST" ? json({ job_id: 7 }, 202) : json({ feeds: [] })
  }
  const client = createFeedsClient(fetcher)
  assert.deepEqual(await client.list("2026-09"), { feeds: [], banner: null, rangeStart: null })
  assert.deepEqual(await client.sync("hl-btc-1h", "2026-09"), { job_id: 7 })
  assert.deepEqual(calls, [
    ["/api/feeds?period=2026-09", { redirect: "error", cache: "no-store" }],
    ["/api/feeds/hl-btc-1h/sync", {
      redirect: "error",
      cache: "no-store",
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: '{"period":"2026-09"}',
    }],
  ])
  await assert.rejects(client.sync("..", "2026-09"), /Invalid feed ID/)
  assert.equal(calls.length, 2)
})

test("404 on the list enables isolated demo fixtures, actions and transitions", async () => {
  const calls: string[] = []
  let now = Date.UTC(2026, 11, 8, 12)
  const client = createFeedsClient(async (input) => {
    calls.push(String(input))
    return new Response(null, { status: 404 })
  }, () => now)
  const period = "2026-11"
  const { feeds, banner } = await client.list(period)
  assert.match(banner!, /Synthetic feed evidence/)
  assert.deepEqual(feeds.map(({ status }) => status).sort(), [
    "complete", "empty", "failed", "no-fetcher", "partial", "retention-limited", "syncing",
  ])
  const target = feeds.find(({ status }) => status === "empty")!
  const { job_id } = await client.sync(target.feed.id, period)
  assert.equal((await client.jobs()).jobs[0].state, "queued")
  assert.equal((await client.detail(target.feed.id, period)).status, "syncing")
  await client.cancel(job_id)
  assert.equal((await client.jobs()).jobs[0].state, "cancelled")
  assert.equal((await client.detail(target.feed.id, period)).status, "empty")
  const retry = await client.sync(target.feed.id, period)
  assert.notEqual(retry.job_id, job_id)
  now += 60_000
  assert.equal((await client.jobs()).jobs[0].state, "done")
  assert.equal((await client.detail(target.feed.id, period)).status, "complete")
  assert.equal((await client.detail(target.feed.id, "2026-10")).status, "empty")
  assert.deepEqual((await client.health()).feeds.map((feed) => feed.follow_state).sort(), ["lagging", "stalled"])
  assert.deepEqual(calls, ["/api/feeds?period=2026-11"])
})

test("job and detail route failures remain visible in API mode", async () => {
  const calls: string[] = []
  const client = createFeedsClient(async (input) => {
    calls.push(String(input))
    switch (String(input)) {
      case "/api/feeds?period=2026-11": return json({ feeds: [] })
      case "/api/jobs": return json({ jobs: [] })
      case "/api/jobs/3/cancel": return json({ error: "unknown route" }, 404)
      case "/api/health": return json({ error: "health unavailable" }, 503)
      case "/api/feeds/missing?period=2026-11": return json({ error: "unknown feed" }, 404)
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
    "/api/feeds?period=2026-11", "/api/jobs", "/api/jobs/3/cancel", "/api/health",
    "/api/feeds/missing?period=2026-11", "/api/feeds/missing/sync",
  ])
})

test("invalid responses and a network or server error never load demo data", async () => {
  const responses = [
    () => json({ error: "archive unavailable" }, 500),
    () => new Response("<html></html>", { status: 200 }),
    () => json({ unexpected: [] }),
    () => json({ feeds: [{ feed: null }] }),
    () => { throw new Error("offline") },
  ]
  for (const [index, response] of responses.entries()) {
    const client = createFeedsClient(async () => response())
    await assert.rejects(client.list("2026-11"), [
      /archive unavailable/, /invalid JSON/i, /invalid feeds/i, /invalid feeds/i, /offline/,
    ][index])
  }
})

test("uses inclusive UTC date ranges only in demo mode and binds jobs and gaps to that range", async () => {
  const calls: string[] = []
  const client = createFeedsClient(async (input) => {
    calls.push(String(input))
    return new Response(null, { status: 404 })
  }, () => Date.UTC(2026, 11, 8, 12))
  const period = "2024-02-28..2024-02-29"
  await assert.rejects(client.list(period), /UTC month/)
  assert.equal((await client.list("2026-12")).rangeStart, "2024-01-01")
  const { feeds } = await client.list(period)
  const feed = feeds.find(row => row.feed.id === "binance-doge-15m")!
  assert.equal(feed.expected_count, 2 * 24 * 4)
  assert.deepEqual((await client.detail(feed.feed.id, period)).gapRanges, [{
    start: Date.UTC(2024, 1, 28) / 60_000,
    end: Date.UTC(2024, 2, 1) / 60_000,
  }])
  await client.sync(feed.feed.id, period)
  assert.equal((await client.jobs()).jobs[0].period, period)
  assert.equal((await client.jobs()).jobs[0].buckets_total, 192)
  await assert.rejects(client.list("2024-02-30..2024-03-01"), /date range/i)
  await assert.rejects(client.list("2024-03-01..2024-02-29"), /date range/i)
  await assert.rejects(client.list("2026-12-08..2026-12-09"), /date range/i)
  assert.deepEqual(calls, ["/api/feeds?period=2026-12"])
})

test("accepts a stale feed from the runner without loading demo data", async () => {
  const feed = {
    feed: {
      id: "cb-btc-1h", venue: "coinbase", instrument: "BTC-USD",
      source: "coinbase-exchange", dataset: "candles", start: "2020-01-01",
      interval_minutes: 60, fetcher: "coinbase_candles",
    },
    period: "2026-12", status: "stale", follow_state: "not following", live_eligible: false,
  }
  const client = createFeedsClient(async () => json({ feeds: [feed] }))
  assert.deepEqual(await client.list("2026-12"), { feeds: [feed], banner: null, rangeStart: null })
})

test("uses measured history and rejects invalid chart samples", async () => {
  const valid = [{ at_ms: 60_000, ingest_latency_ms: 2000, data_age_seconds: 2 },
    { at_ms: 120_000, ingest_latency_ms: null, data_age_seconds: 62 }]
  const detail = {
    feed: { id: "base", venue: "spot", instrument: "BTC", source: "fixture",
      dataset: "candles", start: "2024-02-01", interval_minutes: 1, fetcher: null },
    period: "2024-02", status: "partial", follow_state: "n/a", live_eligible: false,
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
    period: "2024-02", status: "failed", follow_state: "n/a", live_eligible: false,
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

test("cancels a queued job through the same-origin API and surfaces conflicts", async () => {
  const calls: [string, RequestInit | undefined][] = []
  const client = createFeedsClient(async (input, init) => {
    calls.push([String(input), init])
    switch (String(input)) {
      case "/api/jobs": return json({ jobs: [], cancel_queued: true })
      case "/api/jobs/7/cancel": return json({ cancelled: true })
      default: return json({ error: "only queued jobs can be cancelled" }, 409)
    }
  })
  assert.equal((await client.jobs()).cancelDisabledReason, null)
  await client.cancel(7)
  assert.deepEqual(calls[1], ["/api/jobs/7/cancel", { redirect: "error", cache: "no-store", method: "POST" }])
  await assert.rejects(client.cancel(8), /only queued jobs/)
  await assert.rejects(client.cancel(-1), /Invalid job ID/)
  assert.equal(calls.length, 3)
})

test("uses the backend mock flag for feed and job pages", async () => {
  const request = (async (path: string) => Response.json(
    path === "/api/jobs" ? { jobs: [], mock: true } : { feeds: [], mock: true },
  )) as typeof fetch
  const client = createFeedsClient(request)
  assert.equal((await client.list("2026-09")).mock, true)
  assert.equal((await client.jobs()).mock, true)
})
