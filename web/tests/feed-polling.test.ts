import assert from "node:assert/strict"
import test from "node:test"
import { pollFeedRequests } from "../src/lib/feed-polling.ts"

test("polling retries an initial failure, then stops when the job list is idle", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] })
  let attempts = 0
  const failure = new Error("Feed API unavailable")
  const errors: unknown[] = []
  pollFeedRequests(async () => {
    attempts += 1
    if (attempts === 1) throw failure
    return false
  }, error => errors.push(error))
  await Promise.resolve()
  t.mock.timers.tick(2_999)
  assert.equal(attempts, 1)
  t.mock.timers.tick(1)
  assert.equal(attempts, 2)
  await Promise.resolve()
  t.mock.timers.tick(3_000)
  assert.equal(attempts, 2)
  assert.deepEqual(errors, [failure])
})

test("leaving the page prevents an outstanding request from restarting polling", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] })
  const request = Promise.withResolvers<boolean>()
  let attempts = 0
  const stop = pollFeedRequests(signal => {
    attempts += 1
    assert.equal(signal.aborted, false)
    return request.promise
  }, assert.fail)
  t.mock.timers.tick(3_000)
  assert.equal(attempts, 1)
  stop()
  request.resolve(true)
  await Promise.resolve()
  t.mock.timers.tick(3_000)
  assert.equal(attempts, 1)
})
