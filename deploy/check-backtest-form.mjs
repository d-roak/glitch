import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { once } from "node:events"
import { readFile } from "node:fs/promises"
import { createServer, request } from "node:http"
import { setTimeout as delay } from "node:timers/promises"

const token = (await readFile(process.env.GLITCH_FEEDS_PROXY_TOKEN_FILE, "utf8")).trim()
const host = "glitch.test"
const proxy = createServer((incoming, outgoing) => {
  // Emulate the authenticated TLS proxy using the CI container's private IP.
  const upstream = request({
    host: process.env.GLITCH_FEEDS_TEST_IP, port: 8080,
    path: incoming.url, method: incoming.method,
    headers: {
      ...incoming.headers, host, origin: `https://${host}`, "x-glitch-proxy-token": token,
    },
    timeout: 5000,
  }, reply => {
    outgoing.writeHead(reply.statusCode, reply.headers)
    reply.pipe(outgoing)
  })
  upstream.on("timeout", () => upstream.destroy(new Error("Feeds request timed out")))
  upstream.on("error", error => {
    if (!outgoing.headersSent) outgoing.writeHead(502)
    outgoing.end(error.message)
  })
  incoming.pipe(upstream)
})
proxy.listen(0, "127.0.0.1")
await once(proxy, "listening")
const base = `http://127.0.0.1:${proxy.address().port}`

// Ubuntu's hosted runner supplies a matched Chrome and ChromeDriver.
const executable = process.env.CHROMEWEBDRIVER
  ? `${process.env.CHROMEWEBDRIVER}/chromedriver` : "chromedriver"
const driver = spawn(executable, ["--port=9515"], { stdio: "inherit" })
let launchError
driver.on("error", error => { launchError = error })

async function until(check, timeout, description) {
  const end = performance.now() + timeout
  do {
    const value = await check()
    if (value) return value
    await delay(500)
  } while (performance.now() < end)
  assert.fail(description)
}

async function json(url, method = "GET", data, expected = 200, timeout = 10_000) {
  const response = await fetch(url, {
    method,
    ...(data === undefined ? {} : {
      headers: { "content-type": "application/json" }, body: JSON.stringify(data),
    }),
    signal: AbortSignal.timeout(timeout),
  })
  const body = await response.text()
  assert.equal(response.status, expected, body)
  return JSON.parse(body)
}

const driverUrl = "http://127.0.0.1:9515"
let session
try {
  await until(async () => {
    if (launchError) throw launchError
    return fetch(`${driverUrl}/status`, { signal: AbortSignal.timeout(2000) })
      .then(reply => reply.json()).then(({ value }) => value.ready).catch(() => false)
  }, 10_000, "ChromeDriver did not become ready")
  const opened = await json(`${driverUrl}/session`, "POST", {
    capabilities: { alwaysMatch: {
      browserName: "chrome",
      pageLoadStrategy: "eager",
      "goog:chromeOptions": {
        args: ["--headless", "--no-sandbox", "--disable-dev-shm-usage", "--remote-debugging-pipe"],
      },
    } },
  }, 200, 75_000)
  session = `${driverUrl}/session/${opened.value.sessionId}`

  await until(async () => {
    const result = await json(`${base}/api/backtests/archives`)
    const first = result.archives[0]
    return result.mock && first && first.end - first.start === 48 * 3_600_000
  }, 120_000, "No mock archive with a complete default warm-up")
  const template = await json(`${base}/api/strategies/breakout`)
  const { id } = await json(`${base}/api/strategies`, "POST", {
    name: "Browser defaults smoke", source: template.source,
  }, 201)
  await json(`${session}/url`, "POST", { url: `${base}/strategies/${id}?tab=backtests` })
  const execute = async script => (await json(`${session}/execute/sync`, "POST", { script, args: [] })).value
  const runButton = await until(() => execute(`
    return Array.from(document.querySelectorAll("button")).find(
      button => button.textContent.trim() === "Run backtest" && !button.disabled
    ) ?? null
  `), 30_000, "The default backtest form did not become ready")
  await json(`${session}/element/${runButton["element-6066-11e4-a52e-4f735466cecf"]}/click`, "POST", {})

  const trial = await until(async () => {
    const { backtests } = await json(`${base}/api/backtests?strategy_id=${encodeURIComponent(id)}`)
    return backtests[0]
  }, 10_000, "Clicking Run backtest with the untouched defaults did not enqueue a trial")
  await until(async () => {
    const result = await json(`${base}/api/backtests/${trial.backtest_id}`)
    assert.notEqual(result.state, "failed", JSON.stringify(result))
    if (result.state !== "done") return false
    assert.equal(result.mock, true)
    assert.equal(result.equity.length, 49)
    return true
  }, 140_000, "The default backtest did not finish")
  await until(() => execute(`
    const labels = Array.from(document.querySelectorAll("[data-slot=badge], figcaption"),
      element => element.textContent.trim());
    return labels.includes("done") && labels.includes("MOCK") && labels.includes("Equity");
  `), 20_000, "The dashboard did not render the completed mock result")
} finally {
  try {
    if (session) await json(session, "DELETE")
  } finally {
    driver.kill()
    proxy.closeAllConnections()
    proxy.close()
  }
}
