// Test-only responses for the authenticated feeds browser smoke.
const now = Date.UTC(2026, 11, 8, 18)
const pair = { pair: "ETH-USDC", base: "ETH", quote: "USDC", venues: [
  { id: "test-book", name: "Test Exchange", kind: "clob" },
  { id: "test-pool", name: "Test Pool", kind: "amm" },
  { id: "test-private", name: "Test Private Pool", kind: "pamm" },
].map(venue => ({ ...venue, symbol: "ETH-USDC", native_quote_currency: "USDC", instrument: "spot" })) }
const priced = value => ({ status: "ok", value: String(value), source_time_ms: now, unit: "USDC" })
const wrap = data => ({ mock: true, label: "MOCK DATA", ...data })
const unsupported = { status: "not_supported" }
const reference = { venue: "test-book", price: "2000", source_time_ms: now, status: "ok" }
const quote = value => ({ status: "ok", price: String(value) })

export function marketBrowserFixture(target) {
  const { pathname, searchParams } = new URL(target, "http://localhost")
  if (pathname === "/api/markets") return wrap({ markets: [pair] })
  const route = pathname.split("/").slice(3)
  if (route[0] !== pair.pair) return
  const venue = pair.venues.find(venue => venue.id === route[2])
  switch (route[1]) {
    case "quotes": {
      const size = Number(searchParams.get("size"))
      return wrap({
        reference_mid: reference,
        ranking: pair.venues.slice(0, 2).map(({ id }, index) => {
          const offset = (index + 1) * size * 10
          return { venue: id, source_time_ms: now, bid_bps: String(-offset), ask_bps: String(offset), spread_bps: String(2 * offset) }
        }),
        venues: pair.venues.map(({ id }, index) => ({
          venue: id, fee: { label: "Test fee assumption", bps: "2" }, points: Array.from({ length: 10 }, (_, n) => {
            const sample_time_ms = now - (9 - n) * 60_000
            const price = 2000 + Math.sin(n) * 0.3
            const offset = (index + 1) * size
            const unavailable = n === 5 || (index === 2 && n === 9)
            return { sample_time_ms, source_time_ms: sample_time_ms,
              bid: unavailable ? { status: "missing" } : quote(price - offset),
              ask: unavailable ? { status: "insufficient_depth" } : quote(price + offset) }
          }),
        })),
      })
    }
    case "depth":
      return wrap({
        reference_mid: reference,
        venues: pair.venues.map(({ id }, index) => {
          const points = side => [1, 2, 4, 8].map((n, i) => ({
            offset_bps: String(side * n * (index + 1)), cumulative_size: String((index + 1) * 10 ** i),
          }))
          return { venue: id, status: "ok", source_time_ms: now, bids: points(-1), asks: points(1) }
        }),
      })
    case "venues": {
      if (!venue) return
      switch (route[3]) {
        case "candles": {
          if (venue.kind !== "clob") return wrap(unsupported)
          const step = { "5m": 300000, "15m": 900000, "1h": 3600000, "4h": 14400000 }[searchParams.get("interval")]
          return wrap({ interval_ms: step, candles: Array.from({ length: 50 }, (_, i) => {
            const start_ms = now - (50 - i) * step
            const open = 2000 + Math.sin(i / 4) * 20
            const close = open + Math.cos(i / 2) * 4
            return { start_ms, end_ms: start_ms + step, source_time_ms: start_ms + step, status: "ok",
              open: String(open), close: String(close), low: String(Math.min(open, close) - 2),
              high: String(Math.max(open, close) + 2), volume: String(10 + i % 11) }
          }) })
        }
        case "stats":
          return wrap({ mark: priced(2000), oracle: unsupported, volume_24h: priced(150000),
            open_interest: unsupported, funding: unsupported, funding_countdown: unsupported })
        case "book":
          if (venue.kind !== "clob") return wrap({ status: "ok", source_time_ms: now, quotes: [1, 10, 100].map(size =>
            ({ size: String(size), bid: quote(2000 - size / 1000), ask: quote(2000 + size / 1000), source_time_ms: now })) })
          return wrap({
            source_time_ms: now, status: "ok", mid: "2000", imbalance: "0",
            bids: [{ price: "1999.9", size: "2" }, { price: "1999.8", size: "1" }],
            asks: [{ price: "2000.1", size: "1" }, { price: "2000.2", size: "2" }],
          })
        case "trades":
          return venue.kind === "clob" ? wrap({ trades: [{ id: "1", price: "2000", size: "2", side: "buy", source_time_ms: now }] })
            : wrap(unsupported)
      }
    }
  }
}

export async function checkMarketBrowser({ base, execute, visit, until, assert }) {
  await visit(`${base}/data/markets`)
  await until(() => execute('return document.body.innerText.includes("MOCK DATA") && document.body.innerText.includes("Test Exchange")'),
    10000, "Market catalog did not render the test API")
  await visit(`${base}/data/markets/ETH-USDC`)
  await until(() => execute('return document.body.innerText.includes("Tightest") && document.body.innerText.includes("Test fee assumption")'),
    10000, "Cross-venue rankings did not load")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "Market comparison overflows on a phone")
  await execute(`[...document.querySelectorAll("button")].find(button => button.textContent.trim() === "Test Exchange").click()`)
  await until(() => execute('return !document.querySelector(\'[aria-label="Ranked venue quotes"]\').textContent.includes("Test Exchange")'),
    5000, "Venue toggle did not update rankings")
  await visit(`${base}/data/markets/ETH-USDC/test-book`)
  await until(() => execute('return Boolean(document.querySelector("canvas")) && document.body.innerText.includes("Mid 2,000")'),
    10000, "Candles and book did not load under the feeds CSP")
  await execute(`[...document.querySelectorAll("button")].find(button => button.textContent.trim() === "15m").click()`)
  await until(() => execute('return Boolean(document.querySelector("canvas")) && document.querySelector(\'button[aria-pressed="true"]\').textContent.trim() === "15m"'),
    10000, "The interval switch did not reload the candle chart")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "Venue chart overflows on a phone")
  await execute(`[...document.querySelectorAll("button")].find(button => button.textContent.trim() === "Trades").click()`)
  await until(() => execute('return Boolean(document.querySelector(\'[aria-label="Recent trades"]\'))'), 5000, "Trade tab did not load")
  for (const venue of ["test-pool", "test-private"]) {
    await visit(`${base}/data/markets/ETH-USDC/${venue}`)
    await until(() => execute('return Boolean(document.querySelector(\'[aria-label="Pool quote ladder"]\')) && document.body.innerText.includes("Pool depth")'),
      10000, "Pool ladder and depth did not load")
    assert.equal(await execute('return Boolean(document.querySelector(\'[aria-label="Order book levels"]\'))'), false)
  }
}
