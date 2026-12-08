import assert from "node:assert/strict"
import test from "node:test"
import { labPath, readLab } from "../src/lib/lab-api.ts"

test("recognizes research routes independently of feed routes", () => {
  assert.equal(labPath("/studies/"), "/studies")
  assert.equal(labPath("/ledger"), "/ledger")
  assert.equal(labPath("/feeds"), null)
  assert.equal(labPath("/runs/1"), null)
  assert.equal(labPath("/run/1"), "/run/1")
  assert.equal(labPath("/run/01"), null)
  assert.equal(labPath("/funnel"), "/funnel")
})

test("requires the API and preserves unavailable reports and request errors", async t => {
  const request = t.mock.method(globalThis, "fetch", async () =>
    new Response("<html></html>", { headers: { "content-type": "text/html" } }))
  const signal = new AbortController().signal
  await assert.rejects(readLab("/compare", signal), /HTTP 200/)
  assert.deepEqual(request.mock.calls[0].arguments, ["/api/lab/compare", { signal }])

  request.mock.mockImplementation(async () => Response.json({ error: "unavailable" }, { status: 404 }))
  assert.deepEqual(await readLab("/compare", signal), { data: null, mock: false, raw: "" })

  request.mock.mockImplementation(async () => Response.json({}, { status: 500 }))
  await assert.rejects(readLab("/compare", signal), /HTTP 500/)

  request.mock.mockImplementation(async () => new Response('{"mock":true,"rows":[{"n":9007199254740993}]}', {
    headers: { "content-type": "application/json" },
  }))
  const result = await readLab("/compare", signal)
  assert.equal(result.data?.rows[0].n, "9007199254740993")
  assert.equal(result.mock, true)
})

test("run detail uses the router's singular URL and the plural API collection", async t => {
  const request = t.mock.method(globalThis, "fetch", async () =>
    new Response("<html></html>", { headers: { "content-type": "text/html" } }))
  const signal = new AbortController().signal
  request.mock.mockImplementation(async () => Response.json({ kind: "native", mock: true }))
  const loaded = await readLab("/run/2", signal)
  assert.equal(loaded.data?.kind, "native")
  assert.equal(loaded.mock, true)
  assert.deepEqual(request.mock.calls[0].arguments, ["/api/lab/runs/2", { signal }])
  request.mock.mockImplementation(async () => Response.json({ mock: true }, { status: 404 }))
  assert.deepEqual(await readLab("/run/3", signal), { data: null, mock: true, raw: "" })
})
