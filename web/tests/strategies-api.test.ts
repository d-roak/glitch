import assert from "node:assert/strict"
import test from "node:test"
import { createStrategiesClient, parseBacktest, strategyHref, strategyPath } from "../src/lib/strategies-api.ts"

test("strategy routes distinguish the list, IDs and unrelated pages", () => {
  assert.equal(strategyPath("/strategies/"), null)
  assert.equal(strategyPath(strategyHref("hourly-btc")), "hourly-btc")
  assert.equal(strategyPath("/strategies/id/extra"), undefined)
  assert.equal(strategyPath("/strategies/%"), undefined)
  assert.equal(strategyPath("/feeds"), undefined)
})

test("strategy authoring uses same-origin JSON writes and immutable version history", async () => {
  const versions = [{ version: 1, source: "old source" }]
  const client = createStrategiesClient(async (path, request) => {
    assert.equal(request?.redirect, "error")
    switch (`${request?.method} ${path}`) {
      case "GET /api/strategies":
        return Response.json({ strategies: [{ id: 8, name: "Hourly" }] })
      case "POST /api/strategies":
        assert.deepEqual(JSON.parse(String(request?.body)), { name: "Hourly", source: "old source" })
        assert.deepEqual(request?.headers, { "Content-Type": "application/json" })
        return Response.json({ strategy_id: 8 }, { status: 201 })
      case "PUT /api/strategies/8":
        assert.deepEqual(JSON.parse(String(request?.body)), { source: "updated source" })
        versions.push({ version: 2, source: "updated source" })
        return new Response(null, { status: 204 })
      case "GET /api/strategies/8":
        return Response.json({ id: 8, name: "Hourly", versions })
      case "DELETE /api/strategies/8":
        return new Response(null, { status: 204 })
      default: throw new Error(`Unexpected request: ${path}`)
    }
  })
  assert.equal(await client.create("Hourly", "old source"), 8)
  assert.equal((await client.list())[0].id, 8)
  await client.save(8, "updated source")
  assert.deepEqual((await client.detail(8)).versions, [
    { version: 1, source: "old source" }, { version: 2, source: "updated source" },
  ])
  await client.remove(8)
})

function input() {
  const form = new FormData()
  for (const [key, value] of Object.entries({
    feed_id: "btc-1h", start: "2026-01-01", end: "2026-02-01", fee_bps: "2.5", params: '{"lookback":24}',
  })) form.set(key, value)
  return form
}

test("backtest inputs require explicit fees, valid dates and an object of Python parameters", () => {
  const form = input()
  assert.deepEqual(parseBacktest(2, form), {
    version: 2, feed_id: "btc-1h", start: "2026-01-01", end: "2026-02-01", fee_bps: 2.5, params: { lookback: 24 },
  })
  for (const [key, value, error] of [
    ["fee_bps", "", /fee/], ["fee_bps", "-1", /fee/], ["start", "2026-01-40", /end date/],
    ["end", "2026-01-01", /end date/], ["params", "[]", /JSON object/], ["params", "{", /valid JSON/],
  ] as const) {
    const invalid = input()
    invalid.set(key, value)
    assert.throws(() => parseBacktest(2, invalid), error)
  }
})

test("backtest receipts, cancelled attempts and mock results come from the API", async () => {
  const backtest = parseBacktest(2, input())
  const run = {
    state: "running", trial_number: 3, mock: true, live_eligible: false,
    error: null, log: ["Loading candles"], strategy_sha256: "strategy", data_sha256: null,
    summary: null, equity: [], drawdown: [], fills: [],
  }
  const client = createStrategiesClient(async (path, request) => {
    switch (`${request?.method} ${path}`) {
      case "POST /api/strategies/8/backtests":
        assert.deepEqual(JSON.parse(String(request?.body)), backtest)
        return Response.json({ backtest_id: "trial" }, { status: 202 })
      case "GET /api/backtests/trial":
        return Response.json(run)
      case "POST /api/backtests/trial/cancel":
        run.state = "cancelled"
        return new Response(null, { status: 204 })
      case "GET /api/backtests?strategy_id=8":
        return Response.json({ backtests: [
          { id: "failed", state: "failed", mock: true, trial_number: 2 },
          { id: "trial", ...run },
        ] })
      default: throw new Error(`Unexpected request: ${path}`)
    }
  })
  const id = await client.start(8, backtest)
  assert.equal((await client.run(id)).state, "running")
  await client.cancel(id)
  assert.deepEqual((await client.runs(8)).map(run => run.state), ["failed", "cancelled"])
  assert.equal((await client.run(id)).mock, true)
  Object.assign(run, {
    state: "done", summary: { net_return: "0.035", max_drawdown: "-0.01", trades: 1, sharpe: null },
    equity: [{ t: 1700000000000, v: "103.50" }], drawdown: [{ t: 1700000000000, v: "-0.01" }],
    fills: [{ quantity: "0.001", price: "69724.10" }],
  })
  assert.equal((await client.run(id)).equity[0].v, "103.50")
  assert.deepEqual((await client.run(id)).fills, [{ quantity: "0.001", price: "69724.10" }])
  run.live_eligible = true
  await assert.rejects(client.run(id), /invalid backtest response/)
})

test("an absent backend stays visible and produces no demo records", async () => {
  const client = createStrategiesClient(async () => new Response("Not found", { status: 404 }))
  await assert.rejects(client.list(), /HTTP 404/)
  const invalid = createStrategiesClient(async () => Response.json({ backtests: [{ id: "bad", state: "done" }] }))
  await assert.rejects(invalid.runs(1), /invalid backtest list/)
})
