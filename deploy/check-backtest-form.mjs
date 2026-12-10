import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { once } from "node:events"
import { mkdir, readFile, writeFile } from "node:fs/promises"
import { createServer, request } from "node:http"
import { setTimeout as delay } from "node:timers/promises"
import { checkMarketBrowser } from "./check-markets-browser.mjs"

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
  const strategyUrl = `${base}/strategies/${id}`
  const execute = async script => (await json(`${session}/execute/sync`, "POST", { script, args: [] })).value
  const elementId = "element-6066-11e4-a52e-4f735466cecf"
  const editor = () => execute('return document.querySelector(".cm-content")')
  const keys = async (...actions) => json(`${session}/actions`, "POST", {
    actions: [{ type: "key", id: "strategy-keyboard", actions }],
  })
  const down = value => ({ type: "keyDown", value })
  const up = value => ({ type: "keyUp", value })
  const control = "\uE009"
  const shift = "\uE008"
  const enter = "\uE007"
  const escape = "\uE00C"

  await json(`${session}/goog/cdp/execute`, "POST", {
    cmd: "Emulation.setDeviceMetricsOverride",
    params: { width: 390, height: 830, deviceScaleFactor: 1, mobile: false },
  })
  await checkMarketBrowser({
    base, execute, visit: url => json(`${session}/url`, "POST", { url }), until, assert,
  })
  const captureDirectory = process.env.GLITCH_DASHBOARD_SCREENSHOTS
  async function capture(name) {
    if (!captureDirectory) return
    await mkdir(captureDirectory, { recursive: true })
    const { value } = await json(`${session}/screenshot`)
    await writeFile(`${captureDirectory}/${name}.png`, Buffer.from(value, "base64"))
  }

  if (captureDirectory) {
    await json(`${session}/goog/cdp/execute`, "POST", {
      cmd: "Emulation.setDeviceMetricsOverride",
      params: { width: 1280, height: 980, deviceScaleFactor: 1, mobile: false },
    })
  }
  const { feeds } = await json(`${base}/api/feeds`)
  assert.ok(feeds.length > 0, "Mock feed registry is empty")
  const instruments = [...new Set(feeds.map(row => row.feed.instrument))].sort()
  assert.ok(instruments.length > 1, "Mock feed registry needs multiple instruments")
  const instrument = instruments.at(-1)
  await json(`${session}/url`, "POST", { url: `${base}/data/feeds` })
  const instrumentFilter = await until(() => execute(`
    return [...document.querySelectorAll("label")].find(label => label.textContent === "Instrument")?.control;
  `), 15_000, "Live feeds instrument filter did not load")
  await capture("feeds")
  await json(`${session}/element/${instrumentFilter[elementId]}/click`, "POST", {})
  const option = await until(() => execute(`
    return [...document.querySelectorAll('[role="option"]')].find(row => row.textContent === ${JSON.stringify(instrument)});
  `), 5000, "Instrument filter option did not open")
  await json(`${session}/element/${option[elementId]}/click`, "POST", {})
  await until(() => execute(`
    const rows = [...document.querySelectorAll("tbody tr")];
    return rows.length > 0 && rows.every(row => row.querySelector("td button")?.textContent.trim() === ${JSON.stringify(instrument)});
  `), 5000, "Live feed rows did not match the selected instrument")

  const restFeed = "user-rest-source-browser"
  const restPath = `/api/feeds/${restFeed}`
  const mapping = {
    path_template: "/candles/{symbol}?i={interval}&from={start_ms}&to={end_ms}",
    rows: "/candles", time: "/0", open: "/1", high: "/2", low: "/3", close: "/4",
    volume: "/5", pagination: "none",
  }
  await json(`${base}/api/feeds`, "POST", {
    id: restFeed, connector: "rest_candles", instrument: "ETH/USD",
    interval_minutes: 60, start: "2025-01-01", endpoint: "https://provider.example.net",
    rest_settings: mapping,
  }, 201)
  const restDetailUrl = `${base}/data/feeds/${restFeed}`
  await json(`${session}/url`, "POST", { url: restDetailUrl })
  const rowsField = await until(() => execute(`
    return document.querySelector('[role="dialog"] input[name="rows"]');
  `), 15_000, "REST mapping editor did not appear")
  const rowsElement = `${session}/element/${rowsField[elementId]}`
  await json(`${rowsElement}/clear`, "POST", {})
  await json(`${rowsElement}/value`, "POST", { text: "/results" })
  const testSource = await execute(`
    return [...document.querySelectorAll('[role="dialog"] button')]
      .find(button => button.textContent.trim() === "Test endpoint");
  `)
  assert.ok(testSource, "REST editor did not provide a test button")
  await json(`${session}/element/${testSource[elementId]}/click`, "POST", {})
  await until(() => execute(`
    const sample = document.querySelector('[aria-label="Parsed mock sample"] pre');
    return sample && JSON.parse(sample.textContent).length > 0;
  `), 10_000, "Testing the draft did not show parsed rows")
  const testedFeed = await json(`${base}${restPath}`)
  assert.equal(testedFeed.rest_settings.rows, "/candles")
  assert.equal(testedFeed.jobs.length, 0)
  await capture("rest-source-test")
  const saveSource = await execute(`
    return [...document.querySelectorAll('[role="dialog"] button')]
      .find(button => button.textContent.trim() === "Save source");
  `)
  assert.ok(saveSource, "REST editor did not provide a save button")
  await json(`${session}/element/${saveSource[elementId]}/click`, "POST", {})
  await until(async () => {
    const result = await json(`${base}${restPath}`)
    return result.rest_settings.rows === "/results"
  }, 10_000, "Saving the REST source did not persist the mapping")
  await json(`${session}/url`, "POST", { url: restDetailUrl })
  await until(() => execute(`
    return document.querySelector('[role="dialog"] input[name="rows"]')?.value === "/results";
  `), 15_000, "Saved REST mapping did not prefill after reopening")
  await capture("rest-source-edit")

  const chartFeed = "hl-btc-5m"
  assert.ok(feeds.some(row => row.feed.id === chartFeed), "Mock registry is missing the five-minute candle feed")
  await json(`${session}/url`, "POST", { url: `${base}/data/feeds/${chartFeed}` })
  await until(() => execute(`
    const drawer = document.querySelector('[role="dialog"]');
    return drawer?.innerText.includes("MOCK DATA")
      && drawer.innerText.includes("Job history")
      && (drawer.innerText.includes("No jobs to show.") || drawer.innerText.includes("Submitted"));
  `), 15_000, "Live feed detail did not identify mock data and show job history")
  await capture("feed-detail")
  const archiveButton = await execute(`
    return [...document.querySelectorAll('[role="dialog"] button')]
      .find(button => button.textContent.trim() === "View archive coverage");
  `)
  assert.ok(archiveButton, "Live detail is missing the archive action")
  await json(`${session}/element/${archiveButton[elementId]}/click`, "POST", {})
  await until(() => execute(`
    const drawer = document.querySelector('[role="dialog"]');
    return location.pathname === ${JSON.stringify(`/data/archive/${chartFeed}`)}
      && drawer?.innerText.includes("Coverage")
      && drawer.innerText.includes(${JSON.stringify(chartFeed)})
      && [...drawer.querySelectorAll('[role="tab"]')].map(tab => tab.textContent).join("|") === "Gaps|Job history|Quarantine";
  `), 15_000, "Archive action did not open coverage for the same feed")
  await capture("archive-detail")
  await json(`${session}/back`, "POST", {})
  await until(() => execute(`
    return location.pathname === ${JSON.stringify(`/data/feeds/${chartFeed}`)}
      && document.querySelector('[role="dialog"]')?.innerText.includes("View archive coverage");
  `), 15_000, "Browser Back did not restore the live feed detail")
  await json(`${session}/goog/cdp/execute`, "POST", {
    cmd: "Emulation.setDeviceMetricsOverride",
    params: { width: 390, height: 830, deviceScaleFactor: 1, mobile: false },
  })
  await until(() => execute(`
    // Recharts renders tick labels in a separate SVG layer from the axes.
    const axes = [...document.querySelectorAll('[role="dialog"] .recharts-yAxis-tick-labels')];
    return axes.length === 2 && axes.every(axis => {
      const bounds = axis.ownerSVGElement.getBoundingClientRect();
      const labels = [...axis.querySelectorAll("text")];
      return labels.length > 0 && labels.every(label => {
        const tick = label.getBoundingClientRect();
        return tick.width > 0 && tick.left >= bounds.left && tick.right <= bounds.right;
      });
    });
  `), 15_000, "Freshness axis labels clip in the phone-width drawer")
  await capture("feed-detail-narrow")

  await json(`${session}/url`, "POST", { url: `${base}/data/archive` })
  const backfill = await until(() => execute(`
    const button = document.querySelector('button[aria-label="Backfill hl-btc-1h"]:enabled');
    button?.scrollIntoView({ block: "center", inline: "center" });
    return button;
  `), 15_000, "Archive did not show an available mock Backfill")
  await json(`${session}/element/${backfill[elementId]}/click`, "POST", {})
  const receiptLink = await until(() => execute(`
    return document.querySelector('[role="status"] a[href^="/data/jobs?job="]');
  `), 15_000, "Backfill receipt did not link to its accepted job")
  const jobId = await execute(`
    const link = document.querySelector('[role="status"] a[href^="/data/jobs?job="]');
    return new URL(link.href).searchParams.get("job");
  `)
  assert.match(jobId, /^[1-9]\d*$/)
  await json(`${session}/element/${receiptLink[elementId]}/click`, "POST", {})
  await until(() => execute(`
    const row = document.querySelector("tbody tr");
    return location.search === ${JSON.stringify(`?job=${jobId}`)}
      && row?.querySelector("td")?.textContent === ${JSON.stringify(`#${jobId}`)}
      && document.querySelectorAll("tbody tr").length === 1;
  `), 15_000, "The receipt did not open the accepted job")
  await capture("accepted-job")
  await json(`${session}/url`, "POST", { url: `${base}/data/jobs?job=${jobId}` })
  await until(() => execute(`
    return document.querySelector("tbody tr td")?.textContent === ${JSON.stringify(`#${jobId}`)};
  `), 15_000, "The accepted job link did not survive a fresh navigation")

  await json(`${session}/url`, "POST", { url: strategyUrl })
  const editorElement = await until(editor, 30_000, "The strategy editor did not load")
  assert.equal(await execute(`
    const bounds = document.querySelector(".cm-editor").getBoundingClientRect();
    return innerWidth === 390 && bounds.left >= 0 && bounds.right <= innerWidth;
  `), true, "The editor extends beyond the phone-width viewport")
  await json(`${session}/element/${editorElement[elementId]}/click`, "POST", {})
  await keys(down(control), down(shift), down("P"), up("P"), up(shift), up(control))
  await until(() => execute(`
    return Boolean(document.querySelector('[aria-label="Filter editor commands"]'));
  `), 5000, "The palette shortcut did not open the editor commands")
  await keys(down(escape), up(escape))
  await until(() => execute('return document.activeElement?.classList.contains("cm-content")'),
    5000, "Closing the palette did not return focus to the editor")
  const home = "\uE011"
  await keys(down(control), down(home), up(home), up(control), down("x"), up("x"))
  await until(() => execute('return document.body.innerText.includes("Unsaved ·")'),
    5000, "The editor did not mark the draft as unsaved")
  const firstLine = () => execute('return document.querySelector(".cm-line")?.textContent')
  const draftLine = await firstLine()
  assert.ok(draftLine.startsWith("x"))
  assert.equal(await execute(`
    const leaving = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(leaving);
    return leaving.defaultPrevented;
  `), true, "Unsaved edits did not install the unload guard")
  const newTab = await json(`${session}/window/new`, "POST", { type: "tab" })
  await json(`${session}/window`, "POST", { handle: newTab.value.handle })
  await json(`${session}/url`, "POST", { url: strategyUrl })
  await until(() => execute('return document.body.innerText.includes("Local draft recovered")'),
    30_000, "The draft was not recovered in a fresh tab")
  const recoveredEditor = await until(editor, 30_000, "The recovered editor did not load")
  assert.equal(await firstLine(), draftLine)
  await json(`${session}/element/${recoveredEditor[elementId]}/click`, "POST", {})
  await keys(down(control), down(enter), up(enter), up(control))
  await until(() => execute('return new URLSearchParams(location.search).get("tab") === "backtests"'),
    5000, "The backtest shortcut did not open the configuration")
  assert.deepEqual((await json(`${base}/api/backtests?strategy_id=${encodeURIComponent(id)}`)).backtests, [])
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
  async function submitResearchForm(buttonLabel, values) {
    return execute(`
      const button = [...document.querySelectorAll("form button")].find(
        item => item.textContent.trim() === ${JSON.stringify(buttonLabel)} && !item.disabled
      );
      if (!button) return false;
      for (const [name, value] of Object.entries(${JSON.stringify(values)})) {
        button.form.elements.namedItem(name).value = value;
      }
      button.click();
      return true;
    `)
  }
  await until(() => submitResearchForm("Add note", { body: "Inspect archive gaps" }),
    5000, "The dashboard did not offer run notes")
  await until(() => execute('return document.body.innerText.includes("Inspect archive gaps")'),
    5000, "The saved note was not displayed")

  await json(`${session}/url`, "POST", { url: `${base}/strategies?view=gates` })
  const clickButton = label => execute(`
    const button = [...document.querySelectorAll("button")].find(
      item => item.textContent.trim() === ${JSON.stringify(label)} && !item.disabled
    );
    button?.click();
    return Boolean(button);
  `)
  await until(() => clickButton("Add hypothesis"), 5000, "The funnel did not offer drafts")
  assert.equal(await submitResearchForm("Save draft", {
    hypothesis: "Breakout persistence", rationale: "Momentum", failure_mode: "Fees erase the edge",
  }), true)
  await until(() => execute(`
    const draft = [...document.querySelectorAll("details")].find(
      item => item.querySelector("summary")?.textContent === "Breakout persistence"
    );
    if (!draft) return false;
    draft.open = true;
    return true;
  `), 5000, "The saved hypothesis was not displayed")
  assert.equal(await clickButton("Edit hypothesis"), true)
  assert.equal(await submitResearchForm("Save draft", { hypothesis: "Breakout persistence after fees" }), true)
  await until(() => execute('return document.body.innerText.includes("Breakout persistence after fees")'),
    5000, "The revised hypothesis was not displayed")

  await until(() => execute(`
    const link = [...document.links].find(
      item => item.pathname === "/docs/" && item.textContent.trim() === "Docs"
    );
    link?.click();
    return Boolean(link);
  `), 5000, "Docs link did not open the guide")
  await until(() => execute(`return document.querySelector("h1")?.textContent === "Glitch guide"`),
    5000, "The guide did not render")
  assert.equal(await execute(`
    const input = document.querySelector("#search");
    input.value = "front matter";
    input.dispatchEvent(new Event("input"));
    return getComputedStyle(document.documentElement).colorScheme;
  `), "dark")
  await until(() => execute(`
    return [...document.querySelectorAll("#results a")]
      .some(link => link.pathname === "/docs/contributing/docs-style.html");
  `), 5000, "Local guide search did not return the style page")

} finally {
  try {
    if (session) await json(session, "DELETE")
  } finally {
    driver.kill()
    proxy.closeAllConnections()
    proxy.close()
  }
}
