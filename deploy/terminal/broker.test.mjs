import assert from 'node:assert/strict'
import { once } from 'node:events'
import { PassThrough } from 'node:stream'
import { test } from 'node:test'
import WebSocket from 'ws'
import { broker, configuration } from './broker.mjs'
import { eligible } from './docker.mjs'

const origin = 'https://terminal.example'
const secret = 'a'.repeat(64)
const headers = { 'x-terminal-key': secret, 'x-terminal-user': 'test-operator' }
const id = '1'.repeat(64)
const info = {
  Id: id, Name: '/sandbox', State: { Running: true }, Mounts: [],
  HostConfig: { Privileged: false },
  Config: { Labels: { 'io.glitch.terminal': 'allow' } },
}

test('configuration requires authentication and defaults to an empty allowlist', () => {
  assert.throws(() => configuration({ TERMINAL_ORIGIN: origin }))
  const env = { TERMINAL_ORIGIN: origin, TERMINAL_SHARED_KEY: secret }
  assert.equal(configuration(env).names.size, 0)
  assert.throws(() => configuration({ ...env, TERMINAL_ALLOWLIST: 'glitch-terminal-broker' }))
})

test('infrastructure, mounts, and host namespaces are ineligible even with the opt-in label', () => {
  assert(eligible(info, 'sandbox'))
  assert(!eligible({ ...info, Mounts: [{ Type: 'bind' }] }, 'sandbox'))
  assert(!eligible({ ...info, HostConfig: { ...info.HostConfig, PidMode: 'host' } }, 'sandbox'))
  assert(!eligible({
    ...info,
    Config: { Labels: { ...info.Config.Labels, 'com.docker.compose.service': 'socket-proxy' } },
  }, 'sandbox'))
})

test('broker gates upgrades, binds sessions to inspected IDs and validates resize', async t => {
  const calls = []
  const audit = []
  const engine = {
    inspect: async name => { calls.push(name); return info },
    open: async target => {
      calls.push(target)
      return {
        stream: new PassThrough(),
        resize: async (cols, rows) => calls.push([cols, rows]),
      }
    },
  }
  const server = broker({ origin, secret, names: new Set(['sandbox']) }, engine, line => audit.push(JSON.parse(line)))
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  t.after(() => server.close())
  const address = '127.0.0.1:' + server.address().port
  const http = 'http://' + address + '/api/containers'
  assert.equal((await fetch(http)).status, 401)
  assert.deepEqual(await (await fetch(http, { headers })).json(), ['sandbox'])
  calls.length = 0
  async function denied(query, options, status) {
    const ws = new WebSocket('ws://' + address + '/api/exec?' + query, options)
    const [error] = await once(ws, 'error')
    assert.match(error.message, new RegExp(String(status)))
  }
  await denied('container=sandbox', { origin }, 401)
  await denied('container=sandbox', { headers }, 403)
  await denied('container=sandbox', { origin: 'https://dashboard.example', headers }, 403)
  await denied('container=unlisted', { origin, headers }, 403)
  await denied('container=sandbox&privileged=true', { origin, headers }, 400)
  await denied('container=sandbox&user=root&cmd=sh', { origin, headers }, 400)
  assert.deepEqual(calls, [])
  const ws = new WebSocket('ws://' + address + '/api/exec?container=sandbox', { headers, origin })
  const [ready] = await once(ws, 'message')
  assert.equal(ready.toString(), 'ready')
  ws.send(JSON.stringify({ cols: 80, rows: 24 }))
  ws.send(JSON.stringify({ cols: 80, rows: 24, privileged: true }))
  await once(ws, 'close')
  assert.deepEqual(calls, ['sandbox', id, [80, 24]])
  assert.equal(audit.length, 1)
  assert.equal(audit[0].user, 'test-operator')
  assert.equal(audit[0].container, 'sandbox')
  assert.equal(audit[0].reason, 'invalid terminal message')
})
