import assert from "node:assert/strict"
import test from "node:test"
import { canonicalDashboardLocation, containerRoute } from "../src/lib/dashboard-routes.ts"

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
    ["/data", "/data/feeds"],
    ["//", "/strategies"],
  ]) assert.equal(canonicalDashboardLocation(old, ""), target)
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
