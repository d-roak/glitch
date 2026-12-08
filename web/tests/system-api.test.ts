import assert from "node:assert/strict"
import test from "node:test"
import { containerNames, createSystemClient, SystemError, systemPath, terminalUrl, visibleLogLines } from "../src/lib/system-api.ts"

const signal = new AbortController().signal
const query = { container: "bridge.main", q: "alert & status=500", since: "1h" }

test("only container operations have System routes", () => {
  assert.equal(systemPath("/system"), "/system/containers")
  assert.equal(systemPath("/system/logs/"), "/system/logs")
  for (const path of ["/system/services", "/system/network", "/system/overview", "/system/logs/other"]) {
    assert.equal(systemPath(path), undefined)
  }
  assert.deepEqual(containerNames({ containers: [{ name: "bridge.main" }, { name: "bridge.main" }, { name: "unit:host" }] }), ["bridge.main"])
})

test("log reads encode filters and restrict requests to container sources", async () => {
  let calls = 0
  const client = createSystemClient(async (path, init) => {
    calls++
    const url = new URL(String(path), "https://dashboard.example")
    assert.equal(url.pathname, "/api/system/logs")
    assert.deepEqual(Object.fromEntries(url.searchParams), { ...{ source: "container:bridge.main", q: query.q, since: query.since, limit: "500" }, cursor: "opaque&cursor" })
    assert.equal(init?.credentials, "same-origin")
    assert.equal(init?.redirect, "error")
    assert.equal(init?.cache, "no-store")
    assert.equal(init?.signal, signal)
    return Response.json({ lines: ["<script>message</script>"], cursor: "next" })
  })
  assert.deepEqual(await client.logs(query, "opaque&cursor", signal), { lines: ["<script>message</script>"], cursor: "next" })
  await assert.rejects(client.logs({ ...query, container: "unit:host" }, null, signal), /Select an available container/)
  assert.equal(calls, 1)
})

test("failed authentication and non-API responses never produce data", async () => {
  for (const status of [401, 403, 404]) {
    const client = createSystemClient(async () => new Response("sensitive upstream message", { status }))
    await assert.rejects(client.json("containers", signal), error =>
      error instanceof SystemError && error.status === status && !error.message.includes("sensitive"))
  }
  const client = createSystemClient(async () => new Response("<html>", { headers: { "content-type": "text/html" } }))
  await assert.rejects(client.json("terminal", signal), /unexpected response/)
})

test("oversized log snapshots are cancelled before parsing", async () => {
  let cancelled = false
  const body = new ReadableStream({
    start(controller) {
      controller.enqueue(new Uint8Array(1_500_000))
      controller.enqueue(new Uint8Array(500_001))
    },
    cancel() {
      cancelled = true
    },
  })
  const client = createSystemClient(async () => new Response(body, {
    headers: { "content-type": "application/json" },
  }))
  await assert.rejects(client.logs(query, null, signal), /snapshot exceeded the download limit/)
  assert.equal(cancelled, true)
})

test("follow reads SSE across chunk boundaries and resumes after the snapshot", async () => {
  const client = createSystemClient(async (path, init) => {
    const { searchParams } = new URL(String(path), "https://dashboard.example")
    assert.equal(searchParams.get("cursor"), "checkpoint")
    assert.equal(searchParams.get("follow"), "1")
    assert.equal(new Headers(init?.headers).get("accept"), "text/event-stream")
    const body = new ReadableStream({
      start(controller) {
        for (const chunk of [": heartbeat\r\n\r\ndata: {", '"lines":["hello"],\r\ndata: "cursor":"next"}\r', "\n\r\n"]) {
          controller.enqueue(new TextEncoder().encode(chunk))
        }
        controller.close()
      },
    })
    return new Response(body, { headers: { "content-type": "text/event-stream" } })
  })
  const pages: unknown[] = []
  await client.follow(query, "checkpoint", signal, page => pages.push(page))
  assert.deepEqual(pages, [{ lines: ["hello"], cursor: "next" }])
})

test("terminal links require an absolute separate HTTP(S) origin with no userinfo", () => {
  const origin = "https://dashboard.example"
  assert.equal(terminalUrl({ configured: false }, origin), null)
  assert.equal(terminalUrl({ configured: true, url: "https://terminal.example" }, origin), "https://terminal.example/")
  for (const url of ["/terminal", "//other.example", origin + "/terminal", "javascript:alert(1)", "https://user@other.example"]) {
    assert.throws(() => terminalUrl({ configured: true, url }, origin), /separate origin/)
  }
})

test("visible logs retain at most 500 lines and a bounded character window", () => {
  assert.equal(visibleLogLines(Array.from({ length: 600 }, (_, i) => String(i)))[0], "100")
  assert.deepEqual(visibleLogLines(["old", "x".repeat(1_999_994), "newest"]), ["newest"])
})
