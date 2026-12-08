import http from 'node:http'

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
    const deadline = setTimeout(() => req.destroy(new Error('Docker request timed out')), 3000)
    req.once('close', () => clearTimeout(deadline))
    req.on('error', reject)
    if (upgrade) req.on('upgrade', (res, socket, head) => {
      clearTimeout(deadline)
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
const infrastructureServices = new Set(['terminal', 'terminal-broker', 'terminal-proxy', 'socket-proxy'])

export function reservedName(name) {
  return infrastructureServices.has(name.toLowerCase())
    || /^glitch-terminal(?:-|$)/i.test(name)
    || /(?:^|[-_.])socket[-_.]?proxy(?:$|[-_.])/i.test(name)
}

export function eligible(info, name) {
  const host = info?.HostConfig
  return Boolean(!reservedName(name) && info?.Name === '/' + name
    && typeof info.Id === 'string' && idPattern.test(info.Id)
    && info.State?.Running === true && info.State.Paused === false && info.State.Restarting === false
    && !infrastructureServices.has(info.Config?.Labels?.['com.docker.compose.service'])
    && host?.Privileged === false
    && typeof host.NetworkMode === 'string' && host.NetworkMode.length > 0
    && host.NetworkMode !== 'host' && !host.NetworkMode.startsWith('container:')
    && host.PidMode === '' && ['', 'private', 'none'].includes(host.IpcMode)
    && host.UsernsMode === '' && host.UTSMode === '' && ['', 'private'].includes(host.CgroupnsMode)
    && [host.CapAdd, host.Devices, host.DeviceRequests, host.DeviceCgroupRules].every(empty)
    && Array.isArray(info.Mounts) && info.Mounts.every(mount =>
      mount && typeof mount.Destination === 'string'
      && ![mount.Source, mount.Destination].some(path => typeof path === 'string' && /\/docker\.sock$/.test(path))))
}

export const docker = {
  inspect: name => request('GET', `/containers/${encodeURIComponent(name)}/json`),
  async open(id) {
    if (!idPattern.test(id)) throw new Error('Invalid container ID')
    // Command, privilege and attachment options are owned entirely by the broker.
    const exec = await request('POST', `/containers/${id}/exec`, {
      Cmd: ['/bin/sh'], Privileged: false, Tty: true,
      AttachStdin: true, AttachStdout: true, AttachStderr: true,
    })
    if (!idPattern.test(exec?.Id)) throw new Error('Invalid exec ID')
    const socket = await request('POST', `/exec/${exec.Id}/start`, { Detach: false, Tty: true }, true)
    return {
      stream: socket,
      input: bytes => new Promise((resolve, reject) =>
        socket.write(bytes, error => error ? reject(error) : resolve())),
      resize: (cols, rows) => request('POST', `/exec/${exec.Id}/resize?h=${rows}&w=${cols}`),
      stop: () => socket.destroy(),
    }
  },
}
