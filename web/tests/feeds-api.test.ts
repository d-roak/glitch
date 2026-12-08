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
  assert.deepEqual(await client.list("2026-09"), { feeds: [], banner: null })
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
      case "/api/health": return json({ error: "health unavailable" }, 503)
      case "/api/feeds/missing?period=2026-11": return json({ error: "unknown feed" }, 404)
      default: return json({ error: "feed has no fetcher" }, 409)
    }
  })
  await client.list("2026-11")
  assert.match((await client.jobs()).cancelDisabledReason!, /unavailable/)
  await assert.rejects(client.cancel(3), /unavailable/)
  await assert.rejects(client.health(), /health unavailable/)
  await assert.rejects(client.detail("missing", "2026-11"), /unknown feed/)
  await assert.rejects(client.sync("missing", "2026-11"), /feed has no fetcher/)
  assert.deepEqual(calls, [
    "/api/feeds?period=2026-11", "/api/jobs", "/api/health",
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
