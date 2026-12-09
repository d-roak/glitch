import assert from "node:assert/strict"
import test from "node:test"
import { readLiveSources } from "../src/lib/live-sources-api.ts"

const path = "/api/live/venues"
const signal = new AbortController().signal
const source = {
  venue: "coinbase",
  state: "blocked",
  blocked_reason: "adapter_unavailable",
  instruments: ["BTC-USD"],
  requires_terms: false,
  retention_hours: 24,
  payload_bytes_per_stream: 8388608,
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
