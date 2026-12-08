import assert from 'node:assert/strict'
import { once } from 'node:events'
import { connect } from 'node:net'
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
  Id: id, Name: '/sandbox', State: { Running: true, Paused: false, Restarting: false }, Mounts: [],
  HostConfig: {
    Privileged: false, ReadonlyRootfs: true, NetworkMode: 'none', PidMode: '', IpcMode: 'private',
    UsernsMode: '', UTSMode: '', CgroupnsMode: 'private', CapAdd: null, Devices: [],
    DeviceRequests: null, DeviceCgroupRules: null, SecurityOpt: null, GroupAdd: null,
    MaskedPaths: ['/proc/kcore', '/sys/firmware'],
    ReadonlyPaths: ['/proc/sys', '/proc/sysrq-trigger'],
  },
  Config: { User: '65534:65534', Labels: { 'io.glitch.terminal': 'allow' } },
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
  for (const [field, value] of [
    ['PidMode', 'host'], ['UTSMode', 'host'], ['UsernsMode', 'host'], ['CgroupnsMode', 'host'],
    ['DeviceCgroupRules', ['a *:* rwm']], ['MaskedPaths', []], ['ReadonlyPaths', []],
    ['SecurityOpt', ['seccomp=unconfined']], ['SecurityOpt', ['apparmor=unconfined']],
    ['SecurityOpt', ['systempaths=unconfined']],
  ]) {
    assert(!eligible({ ...info, HostConfig: { ...info.HostConfig, [field]: value } }, 'sandbox'), field)
  }
  for (const field of Object.keys(info.HostConfig)) {
    const host = { ...info.HostConfig }
    delete host[field]
    assert(!eligible({ ...info, HostConfig: host }, 'sandbox'), 'missing ' + field)
  }
  assert(!eligible({
    ...info,
    Config: { ...info.Config, Labels: { ...info.Config.Labels, 'com.docker.compose.service': 'socket-proxy' } },
  }, 'sandbox'))
})

test('eligible targets require a numeric non-root user and a read-only root filesystem', () => {
  for (const User of [undefined, null, '', '0', '00', 'root', '0:65534', 'root:65534',
    '0:root', 'root:root', 'operator', '65534', '65534:root', '65534:0', ' 0', '4294967295:42']) {
    assert(!eligible({ ...info, Config: { ...info.Config, User } }, 'sandbox'), String(User))
  }
  assert(eligible(info, 'sandbox'))
  assert(!eligible({ ...info, HostConfig: { ...info.HostConfig, ReadonlyRootfs: false } }, 'sandbox'))
  assert(!eligible({ ...info, HostConfig: { ...info.HostConfig, GroupAdd: ['0'] } }, 'sandbox'))
  assert(eligible({ ...info, HostConfig: { ...info.HostConfig, Tmpfs: {} } }, 'sandbox'))
  assert(!eligible({ ...info, HostConfig: { ...info.HostConfig, Tmpfs: { '/tmp': 'rw' } } }, 'sandbox'))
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
        input: async () => {},
        stop: async () => calls.push('stop'),
        resize: async (cols, rows) => calls.push([cols, rows]),
      }
    },
  }
  const { server, shutdown } = broker({ origin, secret, names: new Set(['sandbox']) }, engine, line => audit.push(JSON.parse(line)))
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  t.after(shutdown)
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
  // The TCP peer can reset immediately after sending an unauthorized upgrade.
  const rejected = connect(server.address().port, '127.0.0.1')
  rejected.on('error', () => rejected.destroy())
  await once(rejected, 'connect')
  rejected.write('GET /api/exec?container=sandbox HTTP/1.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n',
    () => rejected.resetAndDestroy())
  await once(rejected, 'close')
  assert.equal((await fetch(http)).status, 401)
  const ws = new WebSocket('ws://' + address + '/api/exec?container=sandbox', { headers, origin })
  const [ready] = await once(ws, 'message')
  assert.equal(ready.toString(), 'ready')
  ws.send(JSON.stringify({ cols: 80, rows: 24 }))
  ws.send(JSON.stringify({ cols: 80, rows: 24, privileged: true }))
  await once(ws, 'close')
  assert.deepEqual(calls, ['sandbox', id, [80, 24], 'stop'])
  assert.deepEqual(audit.map(record => record.event), ['terminal_session_start', 'terminal_session_end'])
  assert.equal(audit[0].user, 'test-operator')
  assert.equal(audit[0].container, 'sandbox')
  assert.equal(audit[0].session, audit[1].session)
  assert.equal(audit[1].reason, 'invalid terminal message')
  assert.equal(audit[1].cleanup, 'confirmed')
})

test('a cleaning session still occupies a slot until exit is confirmed', async t => {
  const finishes = []
  const audit = []
  const engine = {
    inspect: async () => info,
    open: async () => ({
      stream: new PassThrough(),
      input: async () => {},
      resize: async () => {},
      stop: () => new Promise(resolve => finishes.push(resolve)),
    }),
  }
  const { server, shutdown } = broker({ origin, secret, names: new Set(['sandbox']) }, engine, line => {
    audit.push(JSON.parse(line))
  })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const url = 'ws://127.0.0.1:' + server.address().port + '/api/exec?container=sandbox'
  const sessions = []
  t.after(() => {
    shutdown()
    for (const resolve of finishes) resolve()
  })
  for (let i = 0; i < 4; i++) {
    const ws = new WebSocket(url, { headers, origin })
    sessions.push(ws)
    await once(ws, 'message')
  }
  sessions[0].terminate()
  await once(sessions[0], 'close')
  const refused = new WebSocket(url, { headers, origin })
  const [error] = await once(refused, 'error')
  assert.match(error.message, /503/)
  assert.equal(finishes.length, 1)
  finishes[0]()
  const replacement = new WebSocket(url, { headers, origin })
  await once(replacement, 'message')
  assert.equal(audit.filter(record => record.event === 'terminal_session_end').length, 1)
})
