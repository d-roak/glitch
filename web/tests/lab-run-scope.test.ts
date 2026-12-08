import assert from "node:assert/strict"
import test from "node:test"
import { comparableLabRuns, dashboardEvidenceRuns, declarationTrials, type RunSummary } from "../src/lib/lab-api.ts"

function run(id: string, study: string | null, strategy_id?: string): RunSummary {
  return { id, study, strategy_id, evidence: "UNVERIFIED", recorded_trials: 1, declared_cells: 1, inherited_trials: "unknown" }
}

test("dashboard evidence and comparison use the exact recorded strategy ID", () => {
  const first = run("1", "Dashboard backtest", "breakout")
  const second = run("2", "Dashboard backtest", "breakout")
  const other = run("3", "Dashboard backtest", "breakout-2")
  const archive = run("4", "Dashboard backtest")
  const runs = [first, second, other, archive]
  assert.deepEqual(dashboardEvidenceRuns(runs, "breakout"), [first, second])
  assert.deepEqual(comparableLabRuns(runs, first.id), [first, second])
  assert.deepEqual(comparableLabRuns(runs, archive.id), [archive])
})

test("legacy versions can be compared without grouping unrelated unnamed runs", () => {
  const first = run("1", "legacy")
  const second = run("2", "legacy")
  const unnamed = run("3", null)
  const runs = [first, second, unnamed, run("4", null)]
  assert.deepEqual(comparableLabRuns(runs, first.id), [first, second])
  assert.deepEqual(comparableLabRuns(runs, unnamed.id), [unnamed])
  assert.deepEqual(comparableLabRuns(runs, "5"), [])
})

test("trial ledger scopes by exact declaration and preserves the archived payload", () => {
  const trial = { id: "1", created_at_ms: "1", payload_json: '{"declaration_sha256":"abc","value":9007199254740993}' }
  const other = { ...trial, id: "2", payload_json: '{"declaration_sha256":"abcd"}' }
  assert.deepEqual(declarationTrials([trial, other], "abc"), [trial])
})
