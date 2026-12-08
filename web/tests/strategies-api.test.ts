import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import test from "node:test"
import { createStrategiesClient, parseBacktest, strategyHref, strategyPath } from "../src/lib/strategies-api.ts"

// Mirrors the wire format of the #498 strategies.rs and backtests.rs handlers.
const strategyId = "strategy-0123456789abcdef01234567"
const oldSource = "# Original Python source"
const newSource = "# Revised Python source"
const sha256 = (text: string) => createHash("sha256").update(text).digest("hex")
const oldVersion = sha256(oldSource)
const newVersion = sha256(newSource)
const starter = { id: "breakout", name: "Breakout", version: oldVersion, read_only: true }
const draft = { id: strategyId, name: "Hourly", version: newVersion, read_only: false }
const now = Date.UTC(2026, 2, 1)

test("strategy routes distinguish the list, API IDs and unrelated pages", () => {
  assert.equal(strategyPath("/strategies/"), null)
  assert.equal(strategyPath(strategyHref(strategyId)), strategyId)
  assert.equal(strategyPath("/strategies/id/extra"), undefined)
  assert.equal(strategyPath("/strategies/%"), undefined)
  assert.equal(strategyPath("/strategies/ABC"), undefined)
  assert.equal(strategyPath("/feeds"), undefined)
})

test("strategy responses have content hashes, current source only, and starter mutability", async () => {
  const created = { ...draft, version: oldVersion, source: oldSource, versions: [oldVersion] }
  const edited = { ...draft, source: newSource, versions: [newVersion, oldVersion] }
  const client = createStrategiesClient(async (path, request) => {
    assert.equal(request?.redirect, "error")
    switch (`${request?.method} ${path}`) {
      case "GET /api/strategies":
        return Response.json({ strategies: [starter, draft] })
      case "POST /api/strategies":
        assert.deepEqual(JSON.parse(String(request?.body)), { name: "Hourly", source: oldSource })
        assert.deepEqual(request?.headers, { "Content-Type": "application/json" })
        return Response.json(created, { status: 201 })
      case `PUT /api/strategies/${strategyId}`:
        assert.deepEqual(JSON.parse(String(request?.body)), { source: newSource })
        return Response.json(edited)
      case `GET /api/strategies/${strategyId}`:
        return Response.json(edited)
      case "GET /api/strategies/breakout":
        return Response.json({ ...starter, source: oldSource, versions: [oldVersion] })
      case `DELETE /api/strategies/${strategyId}`:
        return Response.json({ deleted: true })
      default: throw new Error(`Unexpected request: ${path}`)
    }
  })
  assert.equal(await client.create("Hourly", oldSource), strategyId)
  assert.deepEqual(await client.list(), [starter, draft])
  assert.equal((await client.detail("breakout")).read_only, true)
  assert.deepEqual(await client.save(strategyId, newSource), edited)
  assert.deepEqual(await client.detail(strategyId), edited)
  await client.remove(strategyId)
})

function input() {
  const form = new FormData()
  for (const [key, value] of Object.entries({
    feed_id: "hl-btc-1h", start: "2026-02-01T04:00", end: "2026-02-01T06:00", fee_bps: "2.5", params: '{"lookback":24}',
  })) form.set(key, value)
  return form
}

test("backtest inputs serialize UTC hours and a saved content hash in the exact request shape", () => {
  const form = input()
  assert.deepEqual(parseBacktest(oldVersion, form, now), {
    version: oldVersion, feed_id: "hl-btc-1h", start: Date.UTC(2026, 1, 1, 4), end: Date.UTC(2026, 1, 1, 6),
    fee_bps: 2.5, params: { lookback: 24 },
  })
  form.set("params", "null")
  form.set("fee_bps", "0")
  assert.equal(parseBacktest(oldVersion, form, now).params, null)
  assert.throws(() => parseBacktest("1", form, now), /saved version/)
  for (const [key, value, error] of [
    ["fee_bps", "", /fee/], ["fee_bps", "-1", /fee/], ["fee_bps", "10001", /fee/],
    ["start", "2026-02-01", /whole UTC hours/], ["start", "2026-02-30T04:00", /whole UTC hours/],
    ["start", "2026-02-01T04:30", /whole UTC hours/], ["start", "1969-12-31T23:00", /1970/],
    ["start", "2025-01-01T00:00", /512 whole UTC hours/], ["end", "2026-04-01T00:00", /past/],
    ["end", "2026-02-01T04:00", /2 to 512/], ["params", "[]", /JSON object/], ["params", "{", /valid JSON/],
    ["params", JSON.stringify({ value: "界".repeat(1500) }), /4,096 bytes/],
  ] as const) {
    const invalid = input()
    invalid.set(key, value)
    assert.throws(() => parseBacktest(oldVersion, invalid, now), error)
  }
})

test("backtest fees accept zero and fractional fees below the exclusive cap", () => {
  const form = input()
  for (const fee of ["0", "9999.999"]) {
    form.set("fee_bps", fee)
    assert.equal(parseBacktest(oldVersion, form, now).fee_bps, Number(fee))
  }
  form.set("fee_bps", "10000")
  assert.throws(() => parseBacktest(oldVersion, form, now), /below 10,000/)
})

test("backtests accept numeric receipts, paginated trial metadata and actual cancellation responses", async () => {
  const request = parseBacktest(oldVersion, input(), now)
  const metadata = {
    backtest_id: 53, strategy_id: strategyId, state: "running", trial_number: 52, mock: true,
    live_eligible: false, strategy_sha256: oldVersion, data_sha256: null, error: null,
    cancel_requested: false, feed_id: "hl-btc-1h",
  }
  const run = { ...metadata, request, log: "Loading candles", summary: null, equity: [], drawdown: [], fills: [] }
  const client = createStrategiesClient(async (path, init) => {
    switch (`${init?.method} ${path}`) {
      case `POST /api/strategies/${strategyId}/backtests`:
        assert.deepEqual(JSON.parse(String(init?.body)), {
          version: oldVersion, feed_id: "hl-btc-1h", start: Date.UTC(2026, 1, 1, 4),
          end: Date.UTC(2026, 1, 1, 6), fee_bps: 2.5, params: { lookback: 24 },
        })
        return Response.json({ backtest_id: 53 }, { status: 202 })
      case "GET /api/backtests/53":
        return Response.json(run)
      case "POST /api/backtests/53/cancel":
        run.cancel_requested = true
        return Response.json({ cancel_requested: true }, { status: 202 })
      case "POST /api/backtests/52/cancel":
        return Response.json({ cancelled: true })
      case `GET /api/backtests?strategy_id=${strategyId}`:
        return Response.json({ backtests: [...Array(50)].map((_, index) => ({
          ...metadata, backtest_id: 53 - index, trial_number: 52 - index, summary: null,
        })), next_before: 4 })
      case `GET /api/backtests?strategy_id=${strategyId}&before=4`:
        return Response.json({ backtests: [
          { ...metadata, backtest_id: 3, trial_number: 2, state: "cancelled", summary: null },
          { ...metadata, backtest_id: 2, trial_number: 1, state: "failed", error: "runner unavailable", summary: null },
        ], next_before: null })
      default: throw new Error(`Unexpected request: ${path}`)
    }
  })
  const id = await client.start(strategyId, request)
  assert.equal(id, 53)
  assert.equal((await client.run(id)).state, "running")
  assert.equal(await client.cancel(id), "requested")
  assert.equal(await client.cancel(52), "cancelled")
  const runs = await client.runs(strategyId)
  assert.equal(runs.length, 52)
  assert.deepEqual(runs.slice(-2).map(run => run.state), ["cancelled", "failed"])
  assert.equal((await client.run(id)).mock, true)
  Object.assign(run, {
    state: "done", data_sha256: sha256("data"), summary: { net_return: 0.035, max_drawdown: -0.01, trades: 1, sharpe: null },
    equity: [{ t: request.end, v: 103.5 }], drawdown: [{ t: request.end, v: -0.01 }],
    fills: [{ quantity: "0.001", price: "69724.10" }],
  })
  assert.equal((await client.run(id)).equity[0].v, 103.5)
  assert.deepEqual((await client.run(id)).fills, [{ quantity: "0.001", price: "69724.10" }])
  run.live_eligible = true
  await assert.rejects(client.run(id), /invalid backtest response/)
})

test("an absent backend and malformed version details fail visibly", async () => {
  const client = createStrategiesClient(async () => new Response("Not found", { status: 404 }))
  await assert.rejects(client.list(), /HTTP 404/)
  const invalid = createStrategiesClient(async () => Response.json({
    ...draft, source: newSource, versions: [{ version: 1, source: oldSource }],
  }))
  await assert.rejects(invalid.detail(strategyId), /invalid strategy detail/)
})

test("radar metrics distinguish missing values from a valid zero", async () => {
  const absent = {
    key: "profit_factor", label: "Profit factor", value: null, unit: "ratio",
    score: null, bound_low: 0, bound_high: 3, reason: "No losing round trips.",
  }
  const zero = { key: "win_rate", label: "Win rate", value: 0, unit: "percent", score: 0, bound_low: 0, bound_high: 1, reason: null }
  const summary = { net_return: 0, max_drawdown: 0, trades: 1, sharpe: null, metrics: [absent, zero] }
  const client = createStrategiesClient(async () => Response.json({
    state: "done", trial_number: 1, mock: true, live_eligible: false, error: null, log: "",
    strategy_sha256: oldVersion, data_sha256: oldVersion, summary, equity: [], drawdown: [], fills: [],
  }))
  assert.deepEqual((await client.run(1)).summary?.metrics, [absent, zero])
  for (const invalid of [{ ...absent, score: 0 }, { ...zero, score: 1.1 }, { ...zero, bound_high: 0 }, { ...zero, reason: "missing" }]) {
    summary.metrics = [invalid]
    await assert.rejects(client.run(1), /invalid backtest response/)
  }
  summary.metrics = [zero, zero]
  await assert.rejects(client.run(1), /invalid backtest response/)
})

test("uses the server's contiguous archive ranges and defaults", async () => {
  const end = now
  const start = end - 48 * 3_600_000
  const catalog = { mock: true, archives: [
    { id: "cb-btc-1h", start, end, ranges: [[start - 3_600_000, end]] },
  ] }
  const client = createStrategiesClient(async (path, request) => {
    assert.equal(path, "/api/backtests/archives")
    assert.equal(request?.method, "GET")
    return Response.json(catalog)
  })
  assert.deepEqual(await client.archives(), catalog)
})
