// Test-only responses for the authenticated feeds browser smoke.
const now = Date.UTC(2026, 11, 8, 18)
const pair = { id: "ETH-USDC", label: "ETH/USDC", base: "ETH", quote: "USDC", venues: [
  { id: "test-book", name: "Test Exchange", kind: "clob" },
  { id: "test-pool", name: "Test Pool", kind: "amm" },
  { id: "test-private", name: "Test Private Pool", kind: "pamm" },
] }
const priced = value => ({ value, source_time_ms: now })
const wrap = (data, status = "ok") => ({ mock: true, source_time_ms: now, status, data })

export function marketBrowserFixture(target) {
  const { pathname, searchParams } = new URL(target, "http://localhost")
  if (pathname === "/api/markets") return { mock: true, pairs: [pair] }
  const route = pathname.split("/").slice(3)
  if (route[0] !== pair.id) return
  const venue = pair.venues.find(venue => venue.id === route[2])
  switch (route[1]) {
    case "quotes": {
      const size = Number(searchParams.get("size"))
      return wrap(pair.venues.map(({ id }, index) => ({
        venue: id, fee_label: "Test fee assumption", samples: Array.from({ length: 10 }, (_, n) => ({
          source_time_ms: now - (9 - n) * 5000,
          status: n === 5 || (index === 2 && n === 9) ? "missing" : "ok",
          bid: 2000 + Math.sin(n) * 0.3 - (index + 1) * size / 10000,
          ask: 2000 + Math.sin(n) * 0.3 + (index + 1) * size / 10000,
          bid_bps: -(index + 1) * size / 1000, ask_bps: (index + 1) * size / 1000,
        })).map(sample => sample.status === "ok" ? sample :
          { ...sample, bid: null, ask: null, bid_bps: null, ask_bps: null }),
      })))
    }
    case "depth":
      return wrap({
        reference_mid: 2000, reference_venue: pair.venues[0].id, reference_time_ms: now,
        venues: pair.venues.map(({ id }, index) => {
          const points = side => [1, 2, 4, 8].map((n, i) => ({
            offset_bps: side * n * (index + 1), cumulative_size: (index + 1) * 10 ** i,
          }))
          return { venue: id, status: "ok", source_time_ms: now, bids: points(-1), asks: points(1) }
        }),
      })
    case "venues": {
      if (!venue) return
      switch (route[3]) {
        case "candles": {
          if (venue.kind !== "clob") return wrap(null, "not_supported")
          const step = { "5m": 300000, "15m": 900000, "1h": 3600000, "4h": 14400000 }[searchParams.get("interval")]
          return wrap(Array.from({ length: 50 }, (_, i) => {
            const open_time_ms = now - (50 - i) * step
            const open = 2000 + Math.sin(i / 4) * 20
            const close = open + Math.cos(i / 2) * 4
            return { open_time_ms, source_time_ms: open_time_ms + step, open, close,
              low: Math.min(open, close) - 2, high: Math.max(open, close) + 2, volume: 10 + i % 11 }
          }))
        }
        case "stats":
          return wrap({ mark: priced(2000), oracle: null, volume_24h: priced(150000),
            open_interest: null, funding_rate: null, next_funding_ms: null })
        case "book":
          if (venue.kind !== "clob") return wrap([10, 100, 1000].map(size =>
            ({ size, bid: 2000 - size / 1000, ask: 2000 + size / 1000, source_time_ms: now })))
          return wrap({
            bids: [{ price: 1999.9, size: 2 }, { price: 1999.8, size: 1 }],
            asks: [{ price: 2000.1, size: 1 }, { price: 2000.2, size: 2 }],
          })
        case "trades":
          return venue.kind === "clob" ? wrap([{ price: 2000, size: 2, side: "buy", source_time_ms: now }]) : wrap(null, "not_supported")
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
