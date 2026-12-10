import assert from "node:assert/strict"
import { test } from "node:test"
import { readFile } from "node:fs/promises"
import { createServer } from "vite"

test("live and archive views show separate statuses and escape venue text", async () => {
  const vite = await createServer({ server: { middlewareMode: true, ws: false }, appType: "custom" })
  try {
    const { renderFeedTableFixture } = await vite.ssrLoadModule("/tests/feed-table-fixture.tsx")
    const { live, mock, archive } = await renderFeedTableFixture()
    for (const [view, html] of Object.entries({ live, archive })) {
      const badges = [...html.matchAll(/<span[^>]*data-slot="badge"[^>]*>([^<]*)<\/span>/g)].map(match => match[1])
      const golden = await readFile(new URL(`./fixtures/${view}-table-badges.html`, import.meta.url), "utf8")
      assert.equal(badges.map(label => `<span>${label}</span>\n`).join(""), golden)
      assert.match(html, /&lt;img src=x onerror=alert\(1\)&gt;/)
      assert.doesNotMatch(html, /<img src=x/)
    }
    assert.match(live, /Binance WebSocket collection is disabled/)
    assert.match(live, /href="https:\/\/www\.binance\.com\/en\/about-legal\/terms"/)
    assert.doesNotMatch(mock, /Binance WebSocket collection/)
    for (const label of ["Venue", "Instrument", "Interval", "Live status"]) {
      assert.match(live, new RegExp(`<label[^>]*>${label}</label>`))
    }
    assert.match(live, /Showing 8 of 8 feeds/)
    assert.doesNotMatch(live, />Coverage<|>Backfill</)
    assert.doesNotMatch(archive, />Latency<|>Last data</)
  } finally {
    await vite.close()
  }
})
