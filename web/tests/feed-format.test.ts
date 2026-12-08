import assert from "node:assert/strict"
import test from "node:test"

import { coveragePercent, formatAge, formatCoverage, formatLatency, formatUtc } from "../src/lib/feed-format.ts"

test("coverage distinguishes unavailable coverage from an empty archive", () => {
  assert.equal(coveragePercent(null), null)
  assert.equal(formatCoverage({ numerator: 0, denominator: 10 }), "0%")
  assert.equal(formatCoverage({ numerator: 10, denominator: 10 }), "100%")
  assert.equal(formatCoverage({ numerator: 999, denominator: 1000 }), "99.9%")
  assert.equal(formatCoverage({ numerator: 9999, denominator: 10000 }), ">99.9%")
  assert.equal(formatCoverage({ numerator: 1, denominator: 10000 }), "<0.1%")
  assert.equal(formatCoverage({ numerator: 1, denominator: 0 }), "Unavailable")
  assert.equal(formatCoverage({ numerator: 2, denominator: 1 }), "Unavailable")
})

test("latency and freshness preserve recorded zero and distinguish missing evidence", () => {
  assert.equal(formatLatency(0), "0 ms")
  assert.equal(formatLatency(37), "37 ms")
  assert.equal(formatLatency(2250), "2.25 s")
  assert.equal(formatLatency(-1), "Unavailable")
  assert.equal(formatLatency(null), "Unavailable")
  assert.equal(formatAge(0), "0s ago")
  assert.equal(formatAge(3720), "1h 2m ago")
  assert.equal(formatAge(null), "Unavailable")
  assert.equal(formatUtc(1735689600000), "2025-01-01 00:00:00 UTC")
  assert.equal(formatUtc(null), "Unavailable")
})
