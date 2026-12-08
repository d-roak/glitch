import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import { runInNewContext } from 'node:vm'

const script = await readFile(new URL('./terminal.js', import.meta.url), 'utf8')

for (const [search, expected] of [
  ['', ['lab', 'feeds']],
  ['?container=feeds', ['feeds']],
  ['?container=other', []],
]) {
  test(`terminal choices respect the broker inventory (${search || 'direct visit'})`, async () => {
    const options = []
    const controls = {
      form: { addEventListener() {} },
      '#container': { add: option => options.push(option.value), disabled: true },
      '#connect': { disabled: true },
      '#disconnect': { addEventListener() {} },
      '#status': {},
      '#terminal': {},
    }
    await runInNewContext(script, {
      document: { querySelector: key => controls[key] },
      Terminal: class { open() {} onResize() {} onData() {} },
      ResizeObserver: class { observe() {} },
      Option: class { constructor(_label, value) { this.value = value } },
      fetch: async path => {
        assert.equal(path, '/api/containers')
        return { ok: true, json: async () => ['lab', 'feeds'] }
      },
      URLSearchParams,
      location: { search },
      WebSocket: class { constructor() { assert.fail('Navigation must not start a session') } },
    })
    assert.deepEqual(options, expected)
    assert.equal(controls['#connect'].disabled, !expected.length)
  })
}
