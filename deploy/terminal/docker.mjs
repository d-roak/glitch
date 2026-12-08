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
    req.setTimeout(3000, () => req.destroy(new Error('Docker request timed out')))
    req.on('error', reject)
    if (upgrade) req.on('upgrade', (res, socket, head) => {
      socket.setTimeout(0)
      if (res.statusCode !== 101 || res.headers.upgrade?.toLowerCase() !== 'tcp') {
        socket.destroy()
        reject(new Error('Docker refused stream upgrade'))
        return
      }
      socket.pause()
      if (head.length) socket.unshift(head)
      resolve(socket)
    })
    req.end(payload)
  })
}

export function eligible(info, name) {
  const host = info?.HostConfig
  const labels = info?.Config?.Labels
  return Boolean(host && info.Name === '/' + name && idPattern.test(info.Id)
    && info.State?.Running && !info.State.Paused && !info.State.Restarting
    && labels?.['io.glitch.terminal'] === 'allow'
    && !['terminal', 'terminal-broker', 'terminal-proxy', 'socket-proxy'].includes(labels['com.docker.compose.service'])
    && host.Privileged === false && Array.isArray(info.Mounts) && info.Mounts.length === 0
    && ![host.NetworkMode, host.PidMode, host.IpcMode].some(mode => mode === 'host' || mode?.startsWith('container:'))
    && !host.CapAdd?.length && !host.Devices?.length && !host.DeviceRequests?.length)
}

export const docker = {
  inspect: name => request('GET', `/containers/${encodeURIComponent(name)}/json`),
  async open(id) {
    if (!idPattern.test(id)) throw new Error('Invalid container ID')
    // Command, privilege and attachment options are owned entirely by the broker.
    const exec = await request('POST', `/containers/${id}/exec`, {
      Cmd: ['/bin/sh', '-i'], Privileged: false, Tty: true,
      AttachStdin: true, AttachStdout: true, AttachStderr: true,
    })
    if (!idPattern.test(exec?.Id)) throw new Error('Invalid exec ID')
    const stream = await request('POST', `/exec/${exec.Id}/start`, { Detach: false, Tty: true }, true)
    return {
      stream,
      resize: (cols, rows) => request('POST', `/exec/${exec.Id}/resize?w=${cols}&h=${rows}`),
    }
  },
}
