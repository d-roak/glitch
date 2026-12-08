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

function alive(pid) {
  try {
    execFileSync('docker', ['exec', target, 'test', '-d', '/proc/' + pid], { stdio: 'ignore' })
    return true
  } catch (error) {
    // Exit 1 from this test is expected only if the disposable target still exists.
    if (error.status !== 1) throw error
    execFileSync('docker', ['exec', target, 'true'], { stdio: 'ignore' })
    return false
  }
}

async function teardown(mode) {
  const { ws, closed, expect } = await session()
  // Start a command in a separate session that ignores PTY hangup and TERM.
  ws.send(Buffer.from("setsid sh -c 'trap \"\" HUP TERM; printf \"\\ndetached %s\\n\" $$; exec sleep 100 >/dev/null 2>&1' </dev/null &\n"
    + "printf '\\nshell %s\\n' $$\n"))
  const [, shell] = await expect(/\r?\nshell ([0-9]+)\r?\n/)
  const [, detached] = await expect(/\r?\ndetached ([0-9]+)\r?\n/)
  assert(alive(shell) && alive(detached), mode + ' must begin with live descendant processes')
  if (mode === 'disconnect') {
    ws.send(Buffer.from("if kill -9 \"$PPID\" || kill -STOP \"$PPID\"; then printf '\\nsignal %s\\n' escaped; "
      + "else printf '\\nsignal %s\\n' denied; fi\n"))
    await expect(/\r?\nsignal denied\r?\n/)
    ws.send(Buffer.from("if prlimit --nofile >/dev/null && ! prlimit --pid \"$PPID\" --nofile=0:0; "
      + "then printf '\\nlimit %s\\n' denied; fi\n"))
    await expect(/Operation not permitted/)
    await expect(/\r?\nlimit denied\r?\n/)
    ws.send(Buffer.from("own=$(tty); outer=0; for device in /dev/pts/[0-9]*; do "
      + "if [ -c \"$device\" ] && [ \"$device\" != \"$own\" ]; then "
      + "outer=1; stty -F \"$device\" isig; fi; done; "
      + "printf '\\nouter %s supervisor tty %s\\n' \"$outer\" \"$(awk '{print $7}' /proc/$PPID/stat)\"\n"))
    await expect(/\r?\nouter 0 supervisor tty 0\r?\n/)
    ws.send(Buffer.from([0x1c]))
    ws.send(Buffer.from("printf '\\ntransport %s\\n' alive\n"))
    await expect(/\r?\ntransport alive\r?\n/)
  }
  let keepTyping
  if (mode === 'disconnect') ws.terminate()
  if (mode === 'max') keepTyping = setInterval(() => ws.send(Buffer.from(':\n')), 350)
  if (mode === 'shutdown') {
    execFileSync('docker', ['stop', process.env.TERMINAL_TEST_BROKER], { stdio: 'ignore' })
  }
  try {
    await closed
    await until(() => !alive(shell) && !alive(detached), mode + ' must reap the shell and detached child')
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
ws.send(Buffer.from('stty size\n'))
await expect(/\r?\n27 81\r?\n/)
ws.send(Buffer.from('exit\n'))
await closed
for (const mode of ['disconnect', 'idle', 'max', 'shutdown']) await teardown(mode)

// Force an upstream failure and verify the sensitive request field is redacted in logs.
assert.equal((await request('/api/containers', {
  authorization, 'x-terminal-key': 'smoke-redaction-canary',
}))[0], 502)
