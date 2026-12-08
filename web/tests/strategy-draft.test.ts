import assert from "node:assert/strict"
import test from "node:test"
import { readStrategyDraft, writeStrategyDraft } from "../src/lib/strategy-draft.ts"

test("recovers a draft only for its strategy and saved base version", () => {
  const values = new Map<string, string>()
  const storage = {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => { values.set(key, value) },
    removeItem: (key: string) => { values.delete(key) },
  }
  writeStrategyDraft(storage, "abc", "v1", "", "saved")
  assert.equal(readStrategyDraft(storage, "abc", "v1"), "")
  assert.equal(readStrategyDraft(storage, "abc", "v2"), null)
  assert.equal(readStrategyDraft(storage, "def", "v1"), null)
  writeStrategyDraft(storage, "abc", "v1", "saved", "saved")
  assert.equal(readStrategyDraft(storage, "abc", "v1"), null)
})

test("reports a storage failure so the editor can warn about draft loss", () => {
  const failure = new Error("storage blocked")
  const storage = {
    setItem: () => { throw failure },
    removeItem: () => { throw failure },
  }
  assert.throws(() => writeStrategyDraft(storage, "abc", "v1", "draft", "saved"), failure)
})
