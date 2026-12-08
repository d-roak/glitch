import assert from 'node:assert/strict'
import { once } from 'node:events'
import { readFileSync } from 'node:fs'
import https from 'node:https'
import WebSocket from 'ws'

const origin = process.env.TERMINAL_ORIGIN
const target = process.env.TERMINAL_ALLOWLIST
const ca = readFileSync(process.env.TERMINAL_TEST_CA)
const authorization = 'Basic ' + Buffer.from('operator:terminal-smoke-test').toString('base64')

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

assert.equal((await request('/'))[0], 401)
assert.equal((await request('/api/containers', {
  'x-terminal-key': process.env.TERMINAL_SHARED_KEY, 'x-terminal-user': 'forged',
}))[0], 401)
const [status, page] = await request('/', { authorization })
assert.equal(status, 200)
assert.match(page, /Container terminal/)
assert.equal((await request('/vendor/xterm.js', { authorization }))[0], 200)

const [, inventory] = await request('/api/containers', { authorization })
assert.deepEqual(JSON.parse(inventory), [target])
const endpoint = origin.replace(/^https:/, 'wss:') + '/api/exec?container=' + target
const crossOrigin = new WebSocket(endpoint, { ca, origin: 'https://dashboard.example', headers: { authorization } })
const [denied] = await once(crossOrigin, 'error')
assert.match(denied.message, /403/)

const ws = new WebSocket(endpoint, {
  ca, origin, headers: { authorization, 'x-terminal-key': 'forged', 'x-terminal-user': 'forged' },
})
try {
  const [ready] = await once(ws, 'message')
  assert.equal(ready.toString(), 'ready')
  ws.send(JSON.stringify({ cols: 81, rows: 27 }))
  const output = new Promise((resolve, reject) => {
    let seen = ''
    ws.on('error', reject)
    ws.on('message', data => {
      seen += data.toString()
      if (seen.includes('\r\n27 81\r\n')) resolve(seen)
    })
    ws.on('close', () => reject(new Error('PTY closed before resize was confirmed')))
  })
  ws.send(Buffer.from('stty size; exit\n'))
  await output
} finally {
  ws.terminate()
}
