import { randomUUID, timingSafeEqual } from 'node:crypto'
import { createServer } from 'node:http'
import { pathToFileURL } from 'node:url'
import { WebSocketServer } from 'ws'
import { docker, eligible, UnconfirmedExit } from './docker.mjs'

const namePattern = /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/
const userPattern = /^[a-zA-Z0-9_.@-]{1,128}$/
function seconds(value, fallback) {
  if (value === undefined) return fallback * 1000
  if (!/^[1-9][0-9]{0,3}$/.test(value) || Number(value) > fallback) {
    throw new Error('Invalid terminal timeout')
  }
  return Number(value) * 1000
}

export function configuration(env) {
  const origin = new URL(env.TERMINAL_ORIGIN)
  if (origin.protocol !== 'https:' || origin.origin !== env.TERMINAL_ORIGIN
      || !/^[a-f0-9]{64}$/.test(env.TERMINAL_SHARED_KEY ?? '')) {
    throw new Error('Canonical HTTPS origin and 64-character hex shared key required')
  }
  const names = (env.TERMINAL_ALLOWLIST ?? '').split(',').map(name => name.trim()).filter(Boolean)
  if (names.length > 32 || names.some(name => !namePattern.test(name)
      || /^glitch-terminal(?:-|$)/i.test(name)
      || /(?:^|[-_.])socket[-_.]?proxy(?:$|[-_.])/i.test(name))) {
    throw new Error('Invalid terminal allowlist')
  }
  return {
    origin: origin.origin, secret: env.TERMINAL_SHARED_KEY, names: new Set(names),
    idleMs: seconds(env.TERMINAL_IDLE_SECONDS, 300),
    maxMs: seconds(env.TERMINAL_MAX_SECONDS, 1800),
  }
}

function resizeMessage(bytes) {
  try {
    const value = JSON.parse(bytes.toString())
    if (value && Object.keys(value).length === 2
        && [value.cols, value.rows].every(n => Number.isInteger(n) && n >= 1 && n <= 500)) {
      return value
    }
  } catch (error) {
    if (!(error instanceof SyntaxError)) throw error
  }
  return null
}

function relay(ws, { stream, input: sendInput, resize }, end, idleMs) {
  let idle
  function inputActivity() {
    clearTimeout(idle)
    idle = setTimeout(() => end('idle timeout'), idleMs)
  }
  const streamError = () => end('stream error')
  const streamClose = () => end('stream closed')
  function output(chunk) {
    stream.pause()
    ws.send(chunk, { binary: true }, error => {
      if (error) end('browser write failed')
      else stream.resume()
    })
  }
  stream.once('error', streamError)
  stream.once('close', streamClose)
  stream.on('data', output)
  let pending = 0
  let input = Promise.resolve()
  function message(bytes, binary) {
    if (pending >= 16) {
      end('terminal input queue full')
      return
    }
    pending++
    input = input.then(async () => {
      pending--
      if (ws.readyState !== ws.OPEN || stream.destroyed) return
      try {
        if (binary) {
          inputActivity()
          await sendInput(bytes)
        } else {
          const size = resizeMessage(bytes)
          if (!size) {
            end('invalid terminal message')
            return
          }
          await resize(size.cols, size.rows)
        }
      } catch {
        end('terminal input failed')
      }
    })
  }
  ws.on('message', message)
  inputActivity()
  stream.resume()
  return () => {
    clearTimeout(idle)
    ws.off('message', message)
    stream.off('data', output)
    stream.off('error', streamError)
    stream.off('close', streamClose)
  }
}

export function broker(config, engine = docker, audit = line => console.log(line)) {
  const active = new Map()
  let uncertain = false
  let closing = false
  const wss = new WebSocketServer({ noServer: true, maxPayload: 16_384, perMessageDeflate: false })
  function identity(req) {
    const key = Buffer.from(req.headers['x-terminal-key'] ?? '')
    const expected = Buffer.from(config.secret)
    const user = req.headers['x-terminal-user']
    return key.length === expected.length && timingSafeEqual(key, expected)
      && typeof user === 'string' && userPattern.test(user) ? user : null
  }
  const server = createServer(async (req, res) => {
    if (!identity(req)) return res.writeHead(401).end()
    if (req.method !== 'GET' || req.url !== '/api/containers') return res.writeHead(404).end()
    try {
      const names = []
      for (const name of config.names) {
        if (eligible(await engine.inspect(name), name)) names.push(name)
      }
      res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' })
        .end(JSON.stringify(names))
    } catch {
      res.writeHead(502).end()
    }
  })
  server.on('upgrade', (req, socket, head) => {
    const guard = () => socket.destroy()
    socket.on('error', guard)
    function reject(status) {
      socket.setTimeout(1000, guard)
      socket.end(`HTTP/1.1 ${status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`)
      socket.destroySoon()
    }
    const user = identity(req)
    if (!user) return reject('401 Unauthorized')
    if (req.headers.origin !== config.origin) return reject('403 Forbidden')
    const match = /^\/api\/exec\?container=([a-zA-Z0-9][a-zA-Z0-9_.-]{0,127})$/.exec(req.url ?? '')
    if (!match) return reject('400 Bad Request')
    const name = match[1]
    if (!config.names.has(name)) return reject('403 Forbidden')
    if (closing || uncertain || active.size >= 4) return reject('503 Service Unavailable')
    wss.handleUpgrade(req, socket, head, async ws => {
      socket.off('error', guard)
      const context = { session: randomUUID(), user, container: name, start: new Date().toISOString() }
      let reason
      let notifyEnd
      const ended = new Promise(resolve => { notifyEnd = resolve })
      function end(why) {
        if (reason) return
        reason = why
        ws.terminate()
        notifyEnd()
      }
      active.set(ws, end)
      audit(JSON.stringify({ event: 'terminal_session_start', ...context }))
      const absolute = setTimeout(() => end('session timeout'), config.maxMs ?? 1_800_000)
      ws.once('close', () => end('browser disconnected'))
      ws.on('error', () => end('browser error'))
      const earlyInput = () => end('input before session ready')
      ws.on('message', earlyInput)
      let session
      let stopRelay
      let cleanup = 'confirmed'
      try {
        const info = await engine.inspect(name)
        if (!eligible(info, name)) return end('container unavailable')
        if (reason) return
        session = await engine.open(info.Id)
        if (reason) return
        ws.off('message', earlyInput)
        if (session.stream.destroyed) return end('stream closed')
        ws.send('ready')
        stopRelay = relay(ws, session, end, config.idleMs ?? 300_000)
        await ended
      } catch (error) {
        if (error instanceof UnconfirmedExit) cleanup = 'unconfirmed'
        end('container session failed')
      } finally {
        clearTimeout(absolute)
        stopRelay?.()
        try {
          await session?.stop()
        } catch {
          cleanup = 'unconfirmed'
        }
        // Never admit a replacement when the daemon could not confirm exit.
        if (cleanup === 'unconfirmed') uncertain = true
        active.delete(ws)
        audit(JSON.stringify({ event: 'terminal_session_end', ...context,
          end: new Date().toISOString(), reason, cleanup }))
      }
    })
  })
  function shutdown() {
    closing = true
    for (const end of active.values()) end('broker shutdown')
    server.close()
    server.closeAllConnections()
  }
  return { server, shutdown }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { server, shutdown } = broker(configuration(process.env))
  // A replaced broker waits out the target's independent heartbeat lease.
  const listen = setTimeout(() => server.listen(8080, '0.0.0.0'), 12_000)
  process.once('SIGTERM', () => {
    clearTimeout(listen)
    shutdown()
  })
}
