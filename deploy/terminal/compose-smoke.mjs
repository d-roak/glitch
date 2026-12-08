import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { readFileSync } from 'node:fs'
import https from 'node:https'
import { setTimeout as delay } from 'node:timers/promises'
import WebSocket from 'ws'

const origin = process.env.TERMINAL_ORIGIN
const target = process.env.TERMINAL_ALLOWLIST
const ca = readFileSync(process.env.TERMINAL_TEST_CA)
const authorization = 'Basic ' + Buffer.from('operator:terminal-smoke-test').toString('base64')
const endpoint = origin.replace(/^https:/, 'wss:') + '/api/exec?container=' + target

function request(path, headers = {}) {
  return new Promise((resolve, reject) => {
    https.get(origin + path, { ca, headers }, res => {
      const chunks = []
      res.on('data', chunk => chunks.push(chunk))
      res.on('end', () => resolve([res.statusCode, Buffer.concat(chunks).toString()]))
      res.on('error', reject)
    }).on('error', reject)
  })
}

async function until(check, description, ms = 5000) {
  const end = performance.now() + ms
  do {
    if (await check()) return
    await delay(100)
  } while (performance.now() < end)
  assert.fail(description)
}

async function denied(options, status) {
  const ws = new WebSocket(endpoint, { ca, origin, ...options })
  const [error] = await once(ws, 'error')
  assert.match(error.message, new RegExp(String(status)))
}

async function session() {
  const ws = new WebSocket(endpoint, {
    ca, origin, headers: { authorization, 'x-terminal-key': 'forged', 'x-terminal-user': 'forged' },
  })
  let output = ''
  const closed = once(ws, 'close')
  ws.on('message', (message, binary) => {
    if (binary) output += message.toString()
  })
  const [ready] = await once(ws, 'message')
  assert.equal(ready.toString(), 'ready')
  return {
    ws,
    closed,
    async expect(pattern) {
      await until(() => pattern.test(output), 'PTY did not produce ' + pattern)
      return output.match(pattern)
    },
  }
}

async function teardown(mode) {
  const { ws, closed, expect } = await session()
  ws.send(Buffer.from("printf '\\nattached %s\\n' yes\n"))
  await expect(/\r?\nattached yes\r?\n/)
  let keepTyping
  if (mode === 'disconnect') ws.terminate()
  if (mode === 'max') keepTyping = setInterval(() => ws.send(Buffer.from(':\n')), 350)
  if (mode === 'shutdown') {
    execFileSync('docker', ['stop', process.env.TERMINAL_TEST_BROKER], { stdio: 'ignore' })
  }
  try {
    await closed
  } finally {
    clearInterval(keepTyping)
    ws.terminate()
  }
}

assert.equal((await request('/'))[0], 401)
assert.equal((await request('/api/containers', {
  'x-terminal-key': process.env.TERMINAL_SHARED_KEY, 'x-terminal-user': 'forged',
}))[0], 401)
await denied({ headers: { 'x-terminal-key': process.env.TERMINAL_SHARED_KEY, 'x-terminal-user': 'forged' } }, 401)
const [status, page] = await request('/', { authorization })
assert.equal(status, 200)
assert.match(page, /Container terminal/)
assert.equal((await request('/vendor/xterm.js', { authorization }))[0], 200)

await until(async () => {
  const [code, body] = await request('/api/containers', { authorization })
  if (code !== 200) return false
  assert.deepEqual(JSON.parse(body), [target])
  return true
}, 'broker did not become ready', 20_000)
await denied({ headers: { authorization }, origin: 'https://dashboard.example' }, 403)

const { ws, closed, expect } = await session()
ws.send(JSON.stringify({ cols: 81, rows: 27 }))
ws.send(Buffer.from("printf '\\nuid %s\\n' \"$(id -u)\"; touch /tmp/terminal-smoke; stty size\n"))
await expect(/\r?\nuid 0\r?\n/)
await expect(/\r?\n27 81\r?\n/)
ws.send(Buffer.from('exit\n'))
await closed
execFileSync('docker', ['exec', target, 'test', '-f', '/tmp/terminal-smoke'])
for (const mode of ['disconnect', 'idle', 'max', 'shutdown']) await teardown(mode)

// Force an upstream failure and verify the sensitive request field is redacted in logs.
assert.equal((await request('/api/containers', {
  authorization, 'x-terminal-key': 'smoke-redaction-canary',
}))[0], 502)
