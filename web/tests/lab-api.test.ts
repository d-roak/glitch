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

test("reads backend report data and preserves unavailable reports and request errors", async t => {
  const request = t.mock.method(globalThis, "fetch", async () =>
    new Response("<html></html>", { headers: { "content-type": "text/html" } }))
  const signal = new AbortController().signal
  for (const path of ["/compare", "/series-quality", "/maker-competition"] as const) {
    const result = await readLab(path, signal)
    assert.equal(result.data, null)
    assert.equal(result.demo, false)
    assert.equal(result.mock, false)
  }
  assert.deepEqual(request.mock.calls[0].arguments, ["/api/lab/compare", { signal }])

  request.mock.mockImplementation(async () => Response.json({ error: "unavailable" }, { status: 404 }))
  assert.deepEqual(await readLab("/compare", signal), { data: null, demo: false, mock: false, raw: "" })

  request.mock.mockImplementation(async () => Response.json({}, { status: 500 }))
  await assert.rejects(readLab("/compare", signal), /HTTP 500/)

  request.mock.mockImplementation(async () => new Response('{"mock":true,"rows":[{"n":9007199254740993}]}', {
    headers: { "content-type": "application/json" },
  }))
  const result = await readLab("/compare", signal)
  assert.equal(result.data?.rows[0].n, "9007199254740993")
  assert.equal(result.mock, true)
  assert.equal(result.demo, false)
})

test("run detail uses the router's singular URL and the plural API collection", async t => {
  const request = t.mock.method(globalThis, "fetch", async () =>
    new Response("<html></html>", { headers: { "content-type": "text/html" } }))
  const signal = new AbortController().signal
  const demo = await readLab("/run/2", signal)
  assert.equal(demo.data?.kind, "native")
  assert.deepEqual(request.mock.calls[0].arguments, ["/api/lab/runs/2", { signal }])
  assert.equal((await readLab("/run/3", signal)).data, null)
  request.mock.mockImplementation(async () => Response.json({}, { status: 404 }))
  assert.deepEqual(await readLab("/run/2", signal), { data: null, demo: false, mock: false, raw: "" })
})
