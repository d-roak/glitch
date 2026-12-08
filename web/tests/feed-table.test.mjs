import assert from "node:assert/strict"
import { test } from "node:test"
import { readFile } from "node:fs/promises"
import { createServer } from "vite"

test("feed table renders coverage and follow statuses from the API and escapes venue text", async () => {
  const vite = await createServer({ server: { middlewareMode: true, ws: false }, appType: "custom" })
  try {
    const { renderFeedTableFixture } = await vite.ssrLoadModule("/tests/feed-table-fixture.tsx")
    const html = await renderFeedTableFixture()
    const badges = [...html.matchAll(/<span[^>]*data-slot="badge"[^>]*>([^<]*)<\/span>/g)].map(match => match[1])
    const golden = await readFile(new URL("./fixtures/feed-table-badges.html", import.meta.url), "utf8")
    assert.equal(badges.map(label => `<span>${label}</span>\n`).join(""), golden)
    assert.match(html, /&lt;img src=x onerror=alert\(1\)&gt;/)
    assert.doesNotMatch(html, /<img src=x/)
  } finally {
    await vite.close()
  }
})
