export async function checkMarketBrowser({ base, execute, visit, until, assert }) {
  await visit(`${base}/data/markets?legacy=1`)
  await until(() => execute('return location.pathname === "/markets" && location.search === "?legacy=1"'),
    5000, "Legacy market link did not preserve the query")
  const openMobileSidebar = () => until(() => execute(`
    const trigger = document.querySelector("[data-sidebar=trigger]");
    if (!trigger || document.querySelector('[data-slot="sidebar-container"]')) return false;
    trigger.click();
    return true;
  `), 5000, "Mobile sidebar trigger did not render")
  await openMobileSidebar()
  await until(() => execute(`return Boolean(document.querySelector('[data-mobile=true] a[href="/markets"][aria-current="page"]'))`),
    5000, "The Markets link was not active in the phone sidebar")
  const dataGroup = `document.querySelector('button[aria-controls="sidebar-data"]')`
  await execute(`${dataGroup}.click()`)
  await until(() => execute(`return ${dataGroup}.getAttribute("aria-expanded") === "false"`), 5000, "Data group did not collapse")
  await execute(`document.querySelector('a[href="/markets/news"]').click()`)
  await until(() => execute('return location.pathname === "/markets/news" && document.body.innerText.includes("Source health") && !document.querySelector("[data-mobile=true]")'),
    5000, "Sidebar navigation did not open News and dismiss the phone drawer")
  await visit(`${base}/markets/companies`)
  await until(() => execute('return document.body.innerText.includes("Example Crypto Exchange")'),
    5000, "Companies did not load directly")
  await openMobileSidebar()
  await until(() => execute(`return ${dataGroup}?.getAttribute("aria-expanded") === "false"`),
    5000, "The collapsed Data group did not persist across loads")
  await visit(`${base}/markets/news?asset=BTC`)
  await until(() => execute(`const headline = document.querySelector('main a[href="https://example.com/wire/bitcoin-maintenance"]');
    return headline?.target === "_blank" && headline.rel.includes("noopener")
      && document.body.innerText.includes("Source health") && document.body.innerText.includes("MOCK")
      && !document.body.innerText.includes("interoperability recap")`),
    10000, "Direct-load crypto news did not render source health and the filtered mock headline")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "News view overflows on a phone")
  await visit(`${base}/markets`)
  await until(() => execute('return document.body.innerText.includes("MOCK DATA") && document.body.innerText.includes("mock-pamm-a")'),
    10000, "Market catalog did not render the mock feeds API")
  await visit(`${base}/markets/ETH-USDC`)
  await until(() => execute(`const table = document.querySelector('[aria-label="Ranked venue quotes"]');
    return Boolean(table?.textContent.includes("MOCK pool input fee")) && table.textContent.includes("MOCK pAMM quote")
      && [...table.querySelectorAll("tbody tr")].filter(row => row.textContent.includes("MOCK pAMM quote")).length === 2
      && table.textContent.includes("Tightest")
      && document.body.innerText.includes("pre-fee marginal prices")
      && [...document.querySelectorAll("figure figcaption")].some(label => label.textContent.includes("Cumulative depth in ETH"))`),
    10000, "ETH/USDC matched-size pool quotes and depth did not render")
  await visit(`${base}/markets/ETH-USDC/mock-amm`)
  await until(() => execute(`const reserves = document.querySelector('[aria-label="Constant-product reserves"]');
    return Boolean(document.querySelector('[aria-label="Pool quote ladder"]'))
      && reserves?.textContent.includes("1,000 ETH") && reserves.textContent.includes("USDC reserve")
      && document.body.innerText.includes("Average swap prices") && document.body.innerText.includes("Reserve-ratio reference")`),
    10000, "AMM reserves, ladder and pool depth did not render")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "AMM view overflows on a phone")
  await visit(`${base}/markets/ETH-USDC/mock-v3`)
  await until(() => execute(`const ladder = document.querySelector('[aria-label="Pool quote ladder"]');
    return ladder?.querySelectorAll('tbody tr').length === 5 && ladder.textContent.includes("Bid (USDC/ETH)")
      && document.body.innerText.includes("pre-fee marginal prices")`),
    10000, "Concentrated-liquidity ladder and pool depth did not render")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "V3 view overflows on a phone")
  await visit(`${base}/markets/BTC-USD`)
  await until(() => execute('return document.body.innerText.includes("Tightest") && Boolean(document.querySelector(\'[aria-label="Ranked venue quotes"]\'))'),
    10000, "Cross-venue rankings did not load")
  await until(() => execute('return document.body.innerText.includes("BTC headlines")'), 10000, "Crypto market headlines did not load")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "Market comparison overflows on a phone")
  await execute(`[...document.querySelectorAll("button")].find(button => button.textContent.trim() === "Hyperliquid").click()`)
  await until(() => execute('return !document.querySelector(\'[aria-label="Ranked venue quotes"]\').textContent.includes("Hyperliquid")'),
    5000, "Venue toggle did not update rankings")
  await visit(`${base}/markets/BTC-USD/hyperliquid`)
  await until(() => execute('return Boolean(document.querySelector("canvas")) && document.body.innerText.includes("Mid ")'),
    10000, "Candles and book did not load under the feeds CSP")
  await execute(`[...document.querySelectorAll("button")].find(button => button.textContent.trim() === "15m").click()`)
  await until(() => execute('return Boolean(document.querySelector("canvas")) && document.querySelector(\'button[aria-pressed="true"]\').textContent.trim() === "15m"'),
    10000, "The interval switch did not reload the candle chart")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "Venue chart overflows on a phone")
  await execute(`[...document.querySelectorAll("button")].find(button => button.textContent.trim() === "Trades").click()`)
  await until(() => execute('return Boolean(document.querySelector(\'[aria-label="Recent trades"]\'))'), 5000, "Trade tab did not load")
  for (const venue of ["mock-pamm-a", "mock-pamm-b"]) {
    await visit(`${base}/markets/ETH-USDC/${venue}`)
    await until(() => execute(`const ladder = document.querySelector('[aria-label="Pool quote ladder"]');
      return Boolean(ladder?.textContent.includes("Missing")) && document.body.innerText.includes("Block 0x1500000")
        && document.body.innerText.includes("Stale") && document.body.innerText.includes("Pool depth")
        && document.body.innerText.includes("Not supported")`),
      10000, "Block-pinned ladder, missing side or unavailable depth did not render")
    assert.equal(await execute(`return Boolean(document.querySelector('[aria-label="Order book levels"]'))`), false)
    assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "Pool ladder overflows on a phone")
    if (venue === "mock-pamm-b") {
      await execute(`[...document.querySelectorAll('summary')].find(node => node.textContent.includes("Failed quote requests (2)")).click()`)
      assert.equal(await execute(`return document.querySelector('[aria-label="Failed pool quotes"]').innerText.includes("reverted")`), true)
    }
    await execute(`[...document.querySelectorAll("button")].find(button => button.textContent.trim() === "Trades").click()`)
    if (venue === "mock-pamm-a") {
      await until(() => execute(`const table = document.querySelector('[aria-label="Recent trades"]');
        const rows = table?.querySelectorAll('tbody tr');
        return rows?.length === 2 && rows[0].textContent.includes("sell") && rows[1].textContent.includes("buy")
          && document.body.innerText.includes("Swap events from one observed block.")
          && document.body.innerText.includes("Stale")`),
        5000, "Block-pinned trades did not render newest log first as a stale observation")
      assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "Pool trades overflow on a phone")
    } else {
      await until(() => execute(`const heading = [...document.querySelectorAll('[data-slot=card-title]')].find(node => node.textContent === "Recent trades");
        return heading?.closest('[data-slot=card]')?.innerText.includes("Not supported")`),
        5000, "Pool without a swap source did not report unsupported trades")
    }
  }
  await visit(`${base}/markets/companies`)
  await until(() => execute('return document.body.innerText.includes("MOCK DATA") && document.body.innerText.includes("Example Crypto Exchange")'),
    10000, "Companies directory did not render the mock feeds registry")
  await visit(`${base}/markets/companies/mock-exchange`)
  await until(() => execute(`return document.body.innerText.includes("Example Crypto Exchange")
    && document.body.innerText.includes("Last checked (UTC)")
    && document.body.innerText.includes("Recent news")
    && document.querySelector('a[href$="/BTC-USD/coinbase"]') !== null
    && document.querySelector('a[href="https://example.com/"]') !== null`),
    10000, "Direct-load Companies profile did not render provenance and market links")
  assert.equal(await execute('return document.documentElement.scrollWidth <= innerWidth'), true, "Company profile overflows on a phone")

}
