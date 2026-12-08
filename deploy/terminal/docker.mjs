import { once } from 'node:events'
import http from 'node:http'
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
      || !/^[1-9][0-9]{0,9}(?::(?:0|[1-9][0-9]{0,9}))?$/.test(value)) return false
  // Linux reserves the all-ones UID and GID.
  return value.split(':').every(id => Number(id) < 0xffffffff)
}

export function eligible(info, name) {
  const host = info?.HostConfig
  const labels = info?.Config?.Labels
  return Boolean(host && info.Name === '/' + name && typeof info.Id === 'string' && idPattern.test(info.Id)
    && info.State?.Running === true && info.State.Paused === false && info.State.Restarting === false
    && labels?.['io.glitch.terminal'] === 'allow'
    && !['terminal', 'terminal-broker', 'terminal-proxy', 'socket-proxy'].includes(labels['com.docker.compose.service'])
    && host.Privileged === false && host.ReadonlyRootfs === true && nonRootUser(info.Config?.User)
    && Array.isArray(info.Mounts) && info.Mounts.length === 0
    && typeof host.NetworkMode === 'string' && host.NetworkMode.length > 0
    && host.NetworkMode !== 'host' && !host.NetworkMode.startsWith('container:')
    && host.PidMode === '' && ['private', 'none'].includes(host.IpcMode)
    && host.UsernsMode === '' && host.UTSMode === '' && host.CgroupnsMode === 'private'
    && [host.CapAdd, host.Devices, host.DeviceRequests, host.DeviceCgroupRules].every(empty)
    && paths(host.MaskedPaths, ['/proc/kcore', '/sys/firmware'])
    && paths(host.ReadonlyPaths, ['/proc/sys', '/proc/sysrq-trigger'])
    && securityOptions(host.SecurityOpt))
}

async function ready(stream) {
  const signal = AbortSignal.timeout(3000)
  while (stream.readable && !signal.aborted) {
    const byte = stream.read(1)
    if (byte) {
      if (byte[0] !== 2) throw new Error('Target supervisor did not initialize with signal isolation')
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
    if (state === null) return
    if (state.Running === false) {
      if (state.ExitCode === 0) return
      break
    }
    if (state.Running !== true) break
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
      Cmd: ['/usr/local/bin/glitch-terminal-session-v2'], Privileged: false, Tty: true,
      AttachStdin: true, AttachStdout: true, AttachStderr: true,
    })
    if (!idPattern.test(exec?.Id)) throw new Error('Invalid exec ID')
    let stream
    try {
      stream = await request('POST', `/exec/${exec.Id}/start`, { Detach: false, Tty: true }, true)
      await ready(stream)
    } catch (error) {
      stream?.destroy()
      try {
        await waitForExit(exec.Id)
      } catch {
        throw new UnconfirmedExit()
      }
      throw error
    }
    const keepalive = setInterval(() => {
      if (!stream.destroyed && !stream.writableNeedDrain) stream.write(heartbeat)
    }, 1000)
    return {
      stream,
      input: bytes => new Promise((resolve, reject) =>
        stream.write(encodeInput(bytes), error => error ? reject(error) : resolve())),
      resize: (cols, rows) => request('POST', `/exec/${exec.Id}/resize?w=${cols}&h=${rows}`),
      async stop() {
        clearInterval(keepalive)
        if (!stream.destroyed) {
          stream.resume()
          stream.write(terminate)
        }
        try {
          await waitForExit(exec.Id)
        } finally {
          stream.destroy()
        }
      },
    }
  },
}

export class UnconfirmedExit extends Error {}
