import { once } from 'node:events'
import http from 'node:http'
import { Transform } from 'node:stream'
import { setTimeout as delay } from 'node:timers/promises'

const socketPath = '/var/run/docker.sock'
const api = '/v1.44'
const idPattern = /^[a-f0-9]{64}$/

function request(method, path, body, upgrade = false) {
  return new Promise((resolve, reject) => {
    const payload = body === undefined ? undefined : JSON.stringify(body)
    const headers = payload === undefined ? {} : {
      'Content-Type': 'application/json',
      'Content-Length': Buffer.byteLength(payload),
    }
    if (upgrade) Object.assign(headers, { Connection: 'Upgrade', Upgrade: 'tcp' })
    const req = http.request({ socketPath, path: api + path, method, headers, agent: false }, (res) => {
      if (res.statusCode === 404 && method === 'GET') {
        res.resume()
        resolve(null)
        return
      }
      if (upgrade || ![200, 201, 204].includes(res.statusCode)) {
        res.destroy()
        reject(new Error('Docker refused request'))
        return
      }
      const chunks = []
      let size = 0
      res.on('data', chunk => {
        size += chunk.length
        if (size > 2 ** 20) res.destroy(new Error('Docker response too large'))
        else chunks.push(chunk)
      })
      res.on('error', reject)
      res.on('end', () => {
        try {
          resolve(size ? JSON.parse(Buffer.concat(chunks).toString()) : null)
        } catch (error) {
          reject(error)
        }
      })
    })
    req.setTimeout(3000, () => req.destroy(new Error('Docker request timed out')))
    req.on('error', reject)
    if (upgrade) req.on('upgrade', (res, socket, head) => {
      socket.setTimeout(0)
      if (res.statusCode !== 101 || res.headers.upgrade?.toLowerCase() !== 'tcp') {
        socket.destroy()
        reject(new Error('Docker refused stream upgrade'))
        return
      }
      // The upgraded socket is private until a session adopts it.
      socket.on('error', () => socket.destroy())
      socket.pause()
      if (head.length) socket.unshift(head)
      resolve(socket)
    })
    req.end(payload)
  })
}

const empty = value => value === null || (Array.isArray(value) && value.length === 0)
const paths = (value, required) => Array.isArray(value)
  && value.every(path => typeof path === 'string' && path.startsWith('/'))
  && required.every(path => value.includes(path))
const securityOptions = value => empty(value) || (Array.isArray(value)
  && value.every(option => ['no-new-privileges', 'no-new-privileges:true',
    'no-new-privileges=true', 'apparmor=docker-default'].includes(option)))

function nonRootUser(value) {
  if (typeof value !== 'string' || value.trim() !== value
      || !/^[1-9][0-9]{0,9}:[1-9][0-9]{0,9}$/.test(value)) return false
  // Linux reserves the all-ones UID and GID.
  return value.split(':').every(id => Number(id) < 0xffffffff)
}

// Docker can omit Tmpfs when there are no tmpfs mounts.
const noTmpfs = value => value == null
  || (typeof value === 'object' && !Array.isArray(value) && Object.keys(value).length === 0)

export function eligible(info, name) {
  const host = info?.HostConfig
  const labels = info?.Config?.Labels
  return Boolean(host && info.Name === '/' + name && typeof info.Id === 'string' && idPattern.test(info.Id)
    && info.State?.Running === true && info.State.Paused === false && info.State.Restarting === false
    && labels?.['io.glitch.terminal'] === 'allow'
    && !['terminal', 'terminal-broker', 'terminal-proxy', 'socket-proxy'].includes(labels['com.docker.compose.service'])
    && host.Privileged === false && host.ReadonlyRootfs === true && nonRootUser(info.Config?.User)
    && Array.isArray(info.Mounts) && info.Mounts.length === 0 && noTmpfs(host.Tmpfs)
    && typeof host.NetworkMode === 'string' && host.NetworkMode.length > 0
    && host.NetworkMode !== 'host' && !host.NetworkMode.startsWith('container:')
    && host.PidMode === '' && ['private', 'none'].includes(host.IpcMode)
    && host.UsernsMode === '' && host.UTSMode === '' && host.CgroupnsMode === 'private'
    && [host.GroupAdd, host.CapAdd, host.Devices, host.DeviceRequests, host.DeviceCgroupRules].every(empty)
    && paths(host.MaskedPaths, ['/proc/kcore', '/sys/firmware'])
    && paths(host.ReadonlyPaths, ['/proc/sys', '/proc/sysrq-trigger'])
    && securityOptions(host.SecurityOpt))
}

// With Tty disabled, Docker prefixes stdout and stderr frames with an
// eight-byte header. Stream stdout and drop diagnostics, even across chunks.
function outputStream(socket) {
  const header = Buffer.alloc(8)
  let headerBytes = 0
  let remaining = 0
  const output = new Transform({
    transform(chunk, _encoding, callback) {
      let offset = 0
      while (offset < chunk.length) {
        if (!remaining) {
          const count = chunk.copy(header, headerBytes, offset, offset + 8 - headerBytes)
          headerBytes += count
          offset += count
          if (headerBytes < 8) break
          if (![1, 2].includes(header[0]) || header[1] || header[2] || header[3]) {
            return callback(new Error('Invalid Docker stream header'))
          }
          remaining = header.readUInt32BE(4)
          headerBytes = 0
          continue
        }
        const count = Math.min(remaining, chunk.length - offset)
        if (header[0] === 1) this.push(chunk.subarray(offset, offset + count))
        offset += count
        remaining -= count
      }
      callback()
    },
    flush(callback) {
      callback(remaining || headerBytes ? new Error('Truncated Docker stream frame') : undefined)
    },
  })
  output.on('error', () => socket.destroy())
  socket.once('close', () => {
    if (!socket.readableEnded) output.destroy()
  })
  return socket.pipe(output)
}

async function ready(stream) {
  const signal = AbortSignal.timeout(3000)
  while (stream.readable && !signal.aborted) {
    const byte = stream.read(1)
    if (byte) {
      if (byte[0] !== 3) throw new Error('Target supervisor did not initialize with pipe isolation')
      return
    }
    // A close without readable activity also expires at the setup deadline.
    await once(stream, 'readable', { signal })
  }
  throw new Error('Target supervisor did not initialize')
}

async function waitForExit(id) {
  const deadline = performance.now() + 14_000
  do {
    const state = await request('GET', `/exec/${id}/json`)
    if (state?.Running === false) {
      if (state.ExitCode === 0) return
      break
    }
    if (state?.Running !== true) break
    await delay(100)
  } while (performance.now() < deadline)
  throw new Error('Target supervisor exit unconfirmed')
}

const heartbeat = Buffer.from([0, 2])
const terminate = Buffer.from([0, 1])

// Reserve NUL for supervisor commands. Arbitrary PTY input stays binary.
function encodeInput(bytes) {
  const encoded = Buffer.allocUnsafe(bytes.length * 2)
  let length = 0
  for (const byte of bytes) {
    encoded[length++] = byte
    if (byte === 0) encoded[length++] = 0
  }
  return encoded.subarray(0, length)
}

export const docker = {
  inspect: name => request('GET', `/containers/${encodeURIComponent(name)}/json`),
  async open(id) {
    if (!idPattern.test(id)) throw new Error('Invalid container ID')
    // Command, privilege and attachment options are owned entirely by the broker.
    const exec = await request('POST', `/containers/${id}/exec`, {
      Cmd: ['/usr/local/bin/glitch-terminal-session-v3'], Privileged: false, Tty: false,
      AttachStdin: true, AttachStdout: true, AttachStderr: true,
    })
    if (!idPattern.test(exec?.Id)) throw new Error('Invalid exec ID')
    let socket
    let stream
    try {
      socket = await request('POST', `/exec/${exec.Id}/start`, { Detach: false, Tty: false }, true)
      stream = outputStream(socket)
      await ready(stream)
    } catch (error) {
      socket?.destroy()
      try {
        await waitForExit(exec.Id)
      } catch {
        throw new UnconfirmedExit()
      }
      throw error
    }
    const keepalive = setInterval(() => {
      if (!socket.destroyed && !socket.writableNeedDrain) socket.write(heartbeat)
    }, 1000)
    const send = bytes => new Promise((resolve, reject) =>
      socket.write(bytes, error => error ? reject(error) : resolve()))
    return {
      stream,
      input: bytes => send(encodeInput(bytes)),
      resize(cols, rows) {
        const frame = Buffer.from([0, 3, 0, 0, 0, 0])
        frame.writeUInt16BE(cols, 2)
        frame.writeUInt16BE(rows, 4)
        return send(frame)
      },
      async stop() {
        clearInterval(keepalive)
        if (!socket.destroyed) {
          stream.resume()
          socket.write(terminate)
        }
        try {
          await waitForExit(exec.Id)
        } finally {
          socket.destroy()
          stream.destroy()
        }
      },
    }
  },
}

export class UnconfirmedExit extends Error {}
