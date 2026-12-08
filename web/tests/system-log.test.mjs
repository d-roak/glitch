import assert from "node:assert/strict"
import test from "node:test"
import { createServer } from "vite"

test("log output renders HTML-like content as plain text", async () => {
  const vite = await createServer({ server: { middlewareMode: true, ws: false }, appType: "custom" })
  try {
    const { renderLogFixture } = await vite.ssrLoadModule("/tests/system-log-fixture.tsx")
    const html = renderLogFixture()
    assert.match(html, /one\n&lt;img src=x onerror=alert\(1\)&gt;/)
    assert.doesNotMatch(html, /<img/)
  } finally {
    await vite.close()
  }
})
