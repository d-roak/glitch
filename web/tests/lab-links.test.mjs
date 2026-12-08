import assert from "node:assert/strict"
import test from "node:test"
import { createServer } from "vite"

test("run report links stay under the dashboard's Lab proxy prefix", async () => {
  const vite = await createServer({ server: { middlewareMode: true, ws: false }, appType: "custom" })
  try {
    const { renderLabRunLinks } = await vite.ssrLoadModule("/tests/lab-links-fixture.tsx")
    const html = renderLabRunLinks()
    assert.match(html, /href="\/api\/lab\/calibration\/42">Calibration<\/a>/)
    assert.match(html, /href="\/api\/lab\/coverage">Dataset coverage<\/a>/)
    assert.match(html, /href="\/api\/lab\/coverage#fixture">Dataset coverage<\/a>/)
  } finally {
    await vite.close()
  }
})
