import assert from "node:assert/strict"
import test from "node:test"
import { labPath, readLab } from "../src/lib/lab-api.ts"

test("recognizes research routes independently of feed routes", () => {
  assert.equal(labPath("/studies/"), "/studies")
  assert.equal(labPath("/ledger"), "/ledger")
  assert.equal(labPath("/feeds"), null)
  assert.equal(labPath("/runs/1"), null)
})

test("demonstrates only a missing API and preserves unavailable reports and request errors", async t => {
  const request = t.mock.method(globalThis, "fetch", async () =>
    new Response("<html></html>", { headers: { "content-type": "text/html" } }))
  const signal = new AbortController().signal
  assert.equal((await readLab("/compare", signal)).demo, true)
  assert.deepEqual(request.mock.calls[0].arguments, ["/api/lab/compare", { signal }])

  request.mock.mockImplementation(async () => Response.json({ error: "unavailable" }, { status: 404 }))
  assert.deepEqual(await readLab("/compare", signal), { data: null, demo: false, raw: "" })

  request.mock.mockImplementation(async () => Response.json({}, { status: 500 }))
  await assert.rejects(readLab("/compare", signal), /HTTP 500/)

  request.mock.mockImplementation(async () => new Response('{"rows":[{"n":9007199254740993}]}', {
    headers: { "content-type": "application/json" },
  }))
  assert.equal((await readLab("/compare", signal)).data?.rows[0].n, "9007199254740993")
})
