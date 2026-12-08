import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import { request } from "node:http"

const { chromium } = await import(process.env.GLITCH_PLAYWRIGHT_MODULE)
const token = (await readFile(process.env.GLITCH_FEEDS_PROXY_TOKEN_FILE, "utf8")).trim()
const origin = "https://glitch.test"
const browser = await chromium.launch({ channel: "chrome" })
try {
  const page = await browser.newPage()
  // Emulate the authenticated TLS proxy while using the CI container's private IP.
  await page.route(`${origin}/**`, async route => {
    const incoming = route.request()
    const url = new URL(incoming.url())
    const body = incoming.postDataBuffer()
    const response = await new Promise((resolve, reject) => {
      const upstream = request({
        host: process.env.GLITCH_FEEDS_TEST_IP, port: 8080,
        path: url.pathname + url.search, method: incoming.method(),
        headers: {
          ...incoming.headers(), host: url.host, origin, "x-glitch-proxy-token": token,
          ...(body && { "content-length": body.length }),
        },
        timeout: 5000,
      }, reply => {
        const chunks = []
        reply.on("data", chunk => chunks.push(chunk))
        reply.on("end", () => resolve({
          status: reply.statusCode, headers: reply.headers, body: Buffer.concat(chunks),
        }))
        reply.on("error", reject)
      })
      upstream.on("timeout", () => upstream.destroy(new Error("Feeds request timed out")))
      upstream.on("error", reject)
      upstream.end(body)
    })
    await route.fulfill(response)
  })
  // Wait for the hours needed by the supplied breakout strategy.
  await page.goto(`${origin}/api/health`)
  await page.waitForFunction(async () => {
    const result = await fetch("/api/backtests/archives").then(response => response.json())
    return result.archives?.[0]?.end - result.archives?.[0]?.start === 48 * 3_600_000
  }, undefined, { timeout: 120_000, polling: 1000 })
  const id = await page.evaluate(async () => {
    const template = await fetch("/api/strategies/breakout").then(response => response.json())
    const response = await fetch("/api/strategies", {
      method: "POST", headers: { "content-type": "application/json" },
      body: JSON.stringify({ name: "Browser defaults smoke", source: template.source }),
    })
    if (!response.ok) throw new Error(await response.text())
    return (await response.json()).id
  })
  await page.goto(`${origin}/strategies/${id}?tab=backtests`)
  const queued = page.waitForResponse(response => response.url().endsWith("/backtests")
    && response.request().method() === "POST")
  await page.getByRole("button", { name: "Run backtest", exact: true }).click()
  const response = await queued
  assert.equal(response.status(), 202, await response.text())
  const { backtest_id } = await response.json()
  await page.waitForFunction(async id => {
    const trial = await fetch(`/api/backtests/${id}`).then(response => response.json())
    if (trial.state === "failed") throw new Error(trial.error)
    return trial.state === "done" && trial.mock && trial.equity.length === 49
  }, backtest_id, { timeout: 140_000, polling: 1000 })
  await page.getByText("done", { exact: true }).first().waitFor()
  await page.getByText("Equity", { exact: true }).first().waitFor()
  await page.getByText("MOCK", { exact: true }).first().waitFor()
} finally {
  await browser.close()
}
