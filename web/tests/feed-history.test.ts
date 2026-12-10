import assert from "node:assert/strict"
import test from "node:test"
import { formatHistoryTick, freshnessPlot } from "../src/lib/feed-history.ts"

test("age rises until a recorded retrieval, then resets at that timestamp", () => {
  const history = [
    { at_ms: 60_000, data_age_seconds: 10, ingest_latency_ms: null },
    { at_ms: 130_500, data_age_seconds: 1, ingest_latency_ms: 1_500 },
    { at_ms: 195_000, data_age_seconds: 66, ingest_latency_ms: null },
  ]
  assert.deepEqual(freshnessPlot(history), [
    history[0],
    { at_ms: 130_499, data_age_seconds: 80, ingest_latency_ms: null },
    history[1],
    history[2],
  ])
})

test("freshness starts at the first observation and uses measured millisecond latency when available", () => {
  const first = { at_ms: 130_900, data_age_seconds: 0, ingest_latency_ms: 900 }
  const next = { at_ms: 191_100, data_age_seconds: 1, ingest_latency_ms: 1_100 }
  assert.deepEqual(freshnessPlot([]), [])
  assert.deepEqual(freshnessPlot([first]), [first])
  assert.deepEqual(freshnessPlot([first, next]), [
    first,
    { at_ms: next.at_ms - 1, data_age_seconds: 61, ingest_latency_ms: null },
    next,
  ])
})

test("chart ticks compact large values while keeping the axis units", () => {
  assert.equal(formatHistoryTick(0), "0")
  assert.equal(formatHistoryTick(250), "250")
  assert.equal(formatHistoryTick(12_500), "12.5K")
  assert.equal(formatHistoryTick(240_000_000), "240M")
})
