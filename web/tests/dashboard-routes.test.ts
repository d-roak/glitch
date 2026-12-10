import assert from "node:assert/strict"
import test from "node:test"
import { canonicalDashboardLocation, containerRoute, jobHref, selectedJobId } from "../src/lib/dashboard-routes.ts"

test("the landing route stays separate from direct dashboard links", () => {
  assert.equal(canonicalDashboardLocation("/", ""), "/")
  assert.equal(canonicalDashboardLocation("/index.html", "?source=local"), "/?source=local")
  assert.equal(canonicalDashboardLocation("/strategies", ""), "/strategies")
})

test("legacy links open their new navigation context", () => {
  for (const [old, target] of [
    ["/studies/run/42/", "/strategies/lab/42"],
    ["/studies/runs", "/strategies?view=backtests"],
    ["/funnel", "/strategies?view=gates"],
    ["/compare", "/strategies?view=backtests&report=compare"],
    ["/ledger", "/strategies/lab/ledger"],
    ["/maker-competition", "/strategies/lab/maker-competition"],
    ["/series-quality", "/data/quality"],
    ["/system/logs", "/containers"],
    ["/system/terminal", "/containers"],
    ["/data/markets", "/markets"],
    ["/data/markets/ETH-USDC/", "/markets/ETH-USDC"],
    ["/data/markets/ETH-USDC/amm.v1", "/markets/ETH-USDC/amm.v1"],
    ["/data", "/data/feeds"],
    ["/data/markets/ETH-USDC/mock-amm", "/markets/ETH-USDC/mock-amm"],
    ["/markets/news", "/markets/news"],
    ["//", "/strategies"],
  ]) assert.equal(canonicalDashboardLocation(old, ""), target)
  assert.equal(canonicalDashboardLocation("/data/markets/BTC-USD", "?window=5m"), "/markets/BTC-USD?window=5m")
  assert.equal(canonicalDashboardLocation("/archive/btc-1m", "?period=2024-02"),
    "/data/archive/btc-1m?period=2024-02")
})

test("container routes require a single valid container name and known tab", () => {
  assert.deepEqual(containerRoute("/containers"), { name: null, tab: "overview" })
  assert.deepEqual(containerRoute("/containers/lab.worker-1/logs"), { name: "lab.worker-1", tab: "logs" })
  assert.deepEqual(containerRoute("/containers/lab.worker-1/terminal"), { name: "lab.worker-1", tab: "terminal" })
  for (const path of ["/containers/..", "/containers/%2f/logs", "/containers/worker/other", "/containers/worker/logs/extra"]) {
    assert.equal(containerRoute(path), undefined)
  }
})

test("a job receipt links to exactly one positive safe integer job ID", () => {
  const url = new URL(jobHref(42), "https://example.net")
  assert.equal(url.pathname, "/data/jobs")
  assert.equal(selectedJobId(url.searchParams), 42)
  for (const search of ["", "job=0", "job=-1", "job=01", "job=1e2", "job=1.5", "job=9007199254740992", "job=1&job=2"]) {
    assert.equal(selectedJobId(new URLSearchParams(search)), null)
  }
})
