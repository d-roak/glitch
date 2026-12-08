import { timingSafeEqual } from 'node:crypto'
import { createServer } from 'node:http'
import { pathToFileURL } from 'node:url'
import { WebSocketServer } from 'ws'
import { docker, eligible } from './docker.mjs'

const namePattern = /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/
const userPattern = /^[a-zA-Z0-9_.@-]{1,128}$/
const idleMs = 5 * 60_000
const maxMs = 30 * 60_000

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
  return { origin: origin.origin, secret: env.TERMINAL_SHARED_KEY, names: new Set(names) }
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

function relay(ws, { stream, resize }, end) {
  function done(reason) {
    stream.destroy()
    end(reason)
  }
  let idle
  function inputActivity() {
    clearTimeout(idle)
    idle = setTimeout(() => done('idle timeout'), idleMs)
  }
  const absolute = setTimeout(() => done('session timeout'), maxMs)
  ws.once('close', () => {
    clearTimeout(idle)
    clearTimeout(absolute)
    stream.destroy()
  })
  stream.once('error', () => done('stream error'))
  stream.once('close', () => done('stream closed'))
  stream.on('data', chunk => {
    stream.pause()
    ws.send(chunk, { binary: true }, error => {
      if (error) done('browser write failed')
      else stream.resume()
    })
  })
  let pending = 0
  let input = Promise.resolve()
  ws.on('message', (bytes, binary) => {
    if (pending >= 16) {
      done('terminal input queue full')
      return
    }
    pending++
    input = input.then(async () => {
      pending--
      if (stream.destroyed) return
      try {
        if (binary) {
          inputActivity()
          await new Promise((resolve, reject) => stream.write(bytes, error => error ? reject(error) : resolve()))
        } else {
          const size = resizeMessage(bytes)
          if (!size) {
            done('invalid terminal message')
            return
          }
          await resize(size.cols, size.rows)
        }
      } catch {
        done('terminal input failed')
      }
    })
  })
  inputActivity()
  stream.resume()
}

export function broker(config, engine = docker, audit = line => console.log(line)) {
  const active = new Set()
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
    const reject = status => socket.end(`HTTP/1.1 ${status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`)
    const user = identity(req)
    if (!user) return reject('401 Unauthorized')
    if (req.headers.origin !== config.origin) return reject('403 Forbidden')
    const match = /^\/api\/exec\?container=([a-zA-Z0-9][a-zA-Z0-9_.-]{0,127})$/.exec(req.url ?? '')
    if (!match) return reject('400 Bad Request')
    const name = match[1]
    if (!config.names.has(name)) return reject('403 Forbidden')
    if (active.size >= 4) return reject('503 Service Unavailable')
    wss.handleUpgrade(req, socket, head, async ws => {
      active.add(ws)
      const start = new Date().toISOString()
      let reason = 'browser disconnected'
      let closed = false
      let opening = true
      function end(why) {
        if (ws.readyState === ws.OPEN) {
          reason = why
          ws.terminate()
        }
      }
      function finish() {
        if (opening || !closed || !active.delete(ws)) return
        audit(JSON.stringify({ event: 'terminal_session', user, container: name, start,
          end: new Date().toISOString(), reason }))
      }
      ws.once('close', () => {
        closed = true
        finish()
      })
      ws.on('error', () => end('browser error'))
      const earlyInput = () => end('input before session ready')
      ws.on('message', earlyInput)
      try {
        const info = await engine.inspect(name)
        if (!eligible(info, name)) return end('container unavailable')
        if (ws.readyState !== ws.OPEN) return
        const session = await engine.open(info.Id)
        if (ws.readyState !== ws.OPEN) {
          session.stream.destroy()
          return
        }
        ws.off('message', earlyInput)
        ws.send('ready')
        relay(ws, session, end)
      } catch {
        end('container session failed')
      } finally {
        opening = false
        finish()
      }
    })
  })
  server.on('close', () => {
    for (const ws of active) ws.terminate()
  })
  return server
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const server = broker(configuration(process.env))
  server.listen(8080, '0.0.0.0')
  process.once('SIGTERM', () => server.close())
}
