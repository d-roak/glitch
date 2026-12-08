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
  Id: id, Name: '/sandbox', State: { Running: true, Paused: false, Restarting: false },
  HostConfig: {
    Privileged: false, ReadonlyRootfs: false, NetworkMode: 'bridge', PidMode: '',
    IpcMode: 'private', UsernsMode: '', UTSMode: '', CgroupnsMode: 'private',
    Tmpfs: { '/tmp': 'rw' }, GroupAdd: ['12'],
    CapAdd: null, Devices: [], DeviceRequests: null, DeviceCgroupRules: null, SecurityOpt: null,
    MaskedPaths: ['/proc/kcore', '/sys/firmware'],
    ReadonlyPaths: ['/proc/sys', '/proc/sysrq-trigger'],
  },
  Mounts: [],
  Config: { User: '', Labels: null },
}

test('configuration requires authentication and defaults to an empty allowlist', () => {
  assert.throws(() => configuration({ TERMINAL_ORIGIN: origin }))
  const env = { TERMINAL_ORIGIN: origin, TERMINAL_SHARED_KEY: secret }
  assert.equal(configuration(env).names.size, 0)
  assert.equal(configuration(env).bindSources.size, 0)
  assert.deepEqual([...configuration({ ...env, TERMINAL_BIND_SOURCES: '/srv/data,/srv/cache' }).bindSources],
    ['/srv/data', '/srv/cache'])
  for (const path of ['relative', '/srv/../etc', '/srv//data', '/srv/data/']) {
    assert.throws(() => configuration({ ...env, TERMINAL_BIND_SOURCES: path }), path)
  }
  for (const name of ['glitch-terminal-broker', 'terminal', 'terminal-broker', 'sidecar_socket-proxy-2']) {
    assert.throws(() => configuration({ ...env, TERMINAL_ALLOWLIST: name }), name)
  }
})

test('ordinary containers qualify and infrastructure or unsafe Docker configurations are excluded', async () => {
  assert(await eligible(info, 'sandbox'))
  assert(!await eligible(info, 'SandBox'))
  assert(!await eligible({ ...info, Id: 'invalid' }, 'sandbox'))
  assert(!await eligible({ ...info, State: { ...info.State, Paused: true } }, 'sandbox'))
  assert(!await eligible({ ...info, State: { ...info.State, Running: false } }, 'sandbox'))
  assert(!await eligible({ ...info, Mounts: [{ Source: '/var/run/docker.sock', Destination: '/socket' }] }, 'sandbox'))
  for (const [field, value] of [
    ['Privileged', true], ['NetworkMode', 'host'], ['NetworkMode', 'container:other'],
    ['PidMode', 'host'], ['UTSMode', 'host'], ['UsernsMode', 'host'], ['CgroupnsMode', 'host'],
    ['CapAdd', ['SYS_ADMIN']], ['Devices', [{ PathOnHost: '/dev/sda' }]],
    ['DeviceCgroupRules', ['a *:* rwm']], ['MaskedPaths', []], ['ReadonlyPaths', []],
    ...['systempaths=unconfined', 'seccomp=unconfined', 'apparmor=unconfined', 'label=disable']
      .map(option => ['SecurityOpt', [option]]),
  ]) {
    assert(!await eligible({ ...info, HostConfig: { ...info.HostConfig, [field]: value } }, 'sandbox'), field)
  }
  for (const field of Object.keys(info.HostConfig)) {
    if (['ReadonlyRootfs', 'Tmpfs', 'GroupAdd'].includes(field)) continue
    const host = { ...info.HostConfig }
    delete host[field]
    assert(!await eligible({ ...info, HostConfig: host }, 'sandbox'), 'missing ' + field)
  }
  for (const service of ['terminal', 'terminal-broker', 'terminal-proxy', 'socket-proxy']) {
    assert(!await eligible({
      ...info, Config: { Labels: { 'com.docker.compose.service': service } },
    }, 'sandbox'), service)
  }
})

test('bind mounts require exact operator approval and private propagation', async () => {
  const bindSources = new Set(['/srv/terminal-data'])
  async function bind(Source, Propagation = 'rprivate') {
    return eligible({ ...info, Mounts: [{ Type: 'bind', Source, Destination: '/data', Propagation }] },
      'sandbox', undefined, bindSources)
  }
  assert(await bind('/srv/terminal-data'))
  for (const path of ['/', '/run', '/var/run', '/etc', '/proc', '/var/lib/docker',
    '/run/containerd/containerd.sock', '/var/run/docker.sock', '/srv',
    '/srv/terminal-data/child', '/srv/terminal-data/../terminal-data']) {
    assert(!await bind(path), path)
  }
  assert(!await bind('/srv/terminal-data', 'rshared'))
  assert(await eligible({ ...info, Mounts: [{ Type: 'tmpfs', Source: '', Destination: '/scratch' }] }, 'sandbox'))
})

const localVolume = {
  Type: 'volume', Name: 'terminal-data', Driver: 'local',
  Source: '/var/lib/docker/volumes/terminal-data/_data', Destination: '/data',
}
const volumeInfo = {
  Name: localVolume.Name, Driver: 'local', Scope: 'local', Mountpoint: localVolume.Source, Options: null,
}

test('volumes require matching local metadata and no driver options', async () => {
  async function accepts(volume, mount = localVolume) {
    return eligible({ ...info, Mounts: [mount] }, 'sandbox', async name => {
      assert.equal(name, localVolume.Name)
      return volume
    })
  }
  assert(await accepts(volumeInfo))
  assert(await accepts({ ...volumeInfo, Options: {} }))
  for (const volume of [
    null, { ...volumeInfo, Name: 'different' }, { ...volumeInfo, Driver: 'external' },
    { ...volumeInfo, Scope: 'global' }, { ...volumeInfo, Mountpoint: '/run' },
    { ...volumeInfo, Options: undefined }, { ...volumeInfo, Options: [] },
    { ...volumeInfo, Options: { type: 'none', o: 'bind', device: '/run' } },
  ]) assert(!await accepts(volume))
  assert(!await accepts(volumeInfo, { ...localVolume, Driver: 'external' }))
  assert(!await accepts(volumeInfo, { ...localVolume, Name: '../info' }))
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
})

test('four live sessions fill the cap and disconnect releases a slot without inspecting exit', async t => {
  const stops = []
  const audit = []
  const engine = {
    inspect: async () => info,
    open: async () => ({
      stream: new PassThrough(),
      input: async () => {},
      resize: async () => {},
      stop: () => stops.push('attachment closed'),
    }),
  }
  const { server, shutdown } = broker({ origin, secret, names: new Set(['sandbox']) }, engine, line => {
    audit.push(JSON.parse(line))
  })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const url = 'ws://127.0.0.1:' + server.address().port + '/api/exec?container=sandbox'
  const sessions = []
  t.after(shutdown)
  for (let i = 0; i < 4; i++) {
    const ws = new WebSocket(url, { headers, origin })
    sessions.push(ws)
    await once(ws, 'message')
  }
  const refused = new WebSocket(url, { headers, origin })
  const [error] = await once(refused, 'error')
  assert.match(error.message, /503/)
  assert.deepEqual(stops, [])
  const disconnected = once(sessions[0], 'close')
  sessions[0].close()
  await disconnected
  const replacement = new WebSocket(url, { headers, origin })
  await once(replacement, 'message')
  assert.deepEqual(stops, ['attachment closed'])
  assert.equal(audit.filter(record => record.event === 'terminal_session_end').length, 1)
})

test('inventory and exec verify volume options independently', async t => {
  let volume = volumeInfo
  const inspected = []
  const engine = {
    inspect: async () => ({ ...info, Mounts: [localVolume] }),
    inspectVolume: async name => { inspected.push(name); return volume },
    open: async () => assert.fail('exec started against an unsafe volume'),
  }
  const audit = []
  const { server, shutdown } = broker({ origin, secret, names: new Set(['sandbox']) }, engine,
    line => audit.push(JSON.parse(line)))
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  t.after(shutdown)
  const address = '127.0.0.1:' + server.address().port
  const inventory = 'http://' + address + '/api/containers'
  assert.deepEqual(await (await fetch(inventory, { headers })).json(), ['sandbox'])
  volume = { ...volumeInfo, Options: { type: 'none', o: 'bind', device: '/' } }
  const ws = new WebSocket('ws://' + address + '/api/exec?container=sandbox', { headers, origin })
  await once(ws, 'close')
  assert.equal(audit.at(-1).reason, 'container unavailable')
  assert.deepEqual(await (await fetch(inventory, { headers })).json(), [])
  assert.deepEqual(inspected, Array(3).fill(localVolume.Name))
})
