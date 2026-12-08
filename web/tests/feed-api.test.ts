import { strict as assert } from "node:assert"
import { test } from "node:test"

import { createFeedClient } from "../src/lib/feed-api.ts"
import { formatAge, formatLatency, coveragePercent } from "../src/lib/feed-format.ts"

const month = { kind: "month", value: "2026-09" } as const

test("falls back on the feed endpoint's 404 and simulates Sync and Cancel locally", async () => {
  const calls: string[] = []
  const client = createFeedClient(async (path) => {
    calls.push(String(path))
    return new Response(null, { status: 404 })
  })
  const snapshot = await client.dashboard(month)
  assert.equal(snapshot.notice, "DEMO DATA")
  assert.equal(snapshot.feeds.length >= 7, true)
  const id = await client.sync("binance-btc", snapshot.period)
  assert.equal((await client.dashboard(month)).jobs[0]?.id, id)
  await client.cancel(id)
  assert.equal((await client.dashboard(month)).jobs[0]?.state, "cancelled")
  assert.deepEqual(calls, ["/api/feeds?period=2026-09"])
})

test("uses the same-origin month API and accepts the durable receipt", async () => {
  const calls: { path: string, method?: string, body?: BodyInit | null }[] = []
  const client = createFeedClient(async (path, init) => {
    calls.push({ path: String(path), method: init?.method, body: init?.body })
    assert.equal(init?.mode, "same-origin")
    assert.equal(init?.redirect, "error")
    if (init?.method === "POST") return Response.json({ job_id: 17 }, { status: 202 })
    if (String(path) === "/api/jobs") return Response.json({ jobs: [] })
    return Response.json({ feeds: [] })
  })
  const snapshot = await client.dashboard(month)
  assert.equal(snapshot.notice, null)
  assert.equal(snapshot.canCancel, false)
  assert.equal(await client.sync("hl-btc-1h", snapshot.period), 17)
  assert.deepEqual(calls.find((call) => call.method === "POST"), {
    path: "/api/feeds/hl-btc-1h/sync",
    method: "POST",
    body: '{"period":"2026-09"}',
  })
})

test("surfaces API errors without substituting demo data", async () => {
  const client = createFeedClient(async () => Response.json({ error: "archive unavailable" }, { status: 503 }))
  await assert.rejects(client.dashboard(month), /503.*archive unavailable/)
})

test("coverage and latency formatting preserves missing and zero evidence", () => {
  assert.equal(coveragePercent(0, 20), 0)
  assert.equal(coveragePercent(15, 20), 75)
  assert.equal(coveragePercent(0, 0), null)
  assert.equal(coveragePercent(21, 20), null)
  assert.equal(formatLatency(null), "—")
  assert.equal(formatLatency(0), "0 ms")
  assert.equal(formatAge(93_600), "1 d 2 h")
})
