import assert from "node:assert/strict"
import test from "node:test"
import { readLiveSources } from "../src/lib/live-sources-api.ts"

const path = "/api/live/venues"
const signal = new AbortController().signal
const counters = { last_message_ms: 1796904000000, latency_ms: 40, reconnect_count: 1, gap_count: 2 }
const source = {
  venue: "coinbase",
  state: "blocked",
  blocked_reason: "http_451",
  ...counters,
  instruments: ["BTC-USD"],
  requires_terms: false,
  terms_accepted: false,
  retention_hours: 24,
  payload_bytes_per_stream: 8388608,
  streams: [{ instrument: "BTC-USD", state: "blocked", blocked_reason: "http_451", ...counters, records: 9, books: 3 }],
}

test("reads the service's configured sources and preserves blocked reasons", async context => {
  const payload = { venues: [source], mock: false }
  context.mock.method(globalThis, "fetch", async (url, options) => {
    assert.equal(url, path)
    assert.equal(options.signal, signal)
    return Response.json(payload)
  })
  assert.deepEqual(await readLiveSources(path, signal), payload)
})

test("rejects a blocked source without a reason", async context => {
  context.mock.method(globalThis, "fetch", async () =>
    Response.json({ venues: [{ ...source, blocked_reason: null }], mock: false }))
  await assert.rejects(readLiveSources(path, signal), /Invalid live source status response/)
})

test("rejects an unknown stream state", async context => {
  const streams = [{ ...source.streams[0], state: "paused", blocked_reason: null }]
  context.mock.method(globalThis, "fetch", async () =>
    Response.json({ venues: [{ ...source, streams }], mock: false }))
  await assert.rejects(readLiveSources(path, signal), /Invalid live source status response/)
})
