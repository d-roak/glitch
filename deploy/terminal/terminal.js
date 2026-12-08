const form = document.querySelector('form')
const select = document.querySelector('#container')
const connect = document.querySelector('#connect')
const disconnect = document.querySelector('#disconnect')
const status = document.querySelector('#status')
const viewport = document.querySelector('#terminal')
const term = new Terminal({ disableStdin: true, scrollback: 1000 })
term.open(viewport)
let socket
let ready = false

function fit() {
  const screen = viewport.querySelector('.xterm-screen')
  const cols = Math.max(2, Math.min(500, Math.floor(viewport.clientWidth / (screen.offsetWidth / term.cols)) - 3))
  const rows = Math.max(2, Math.min(500, Math.floor(viewport.clientHeight / (screen.offsetHeight / term.rows)) - 2))
  if (Number.isFinite(cols) && Number.isFinite(rows)) term.resize(cols, rows)
}

term.onResize(({ cols, rows }) => {
  if (ready && socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ cols, rows }))
})
new ResizeObserver(fit).observe(viewport)
term.onData(value => {
  if (ready && socket.readyState === WebSocket.OPEN) socket.send(new TextEncoder().encode(value))
})

form.addEventListener('submit', event => {
  event.preventDefault()
  if (socket || !select.value) return
  const url = new URL('/api/exec', location.href)
  url.protocol = 'wss:'
  url.searchParams.set('container', select.value)
  socket = new WebSocket(url)
  socket.binaryType = 'arraybuffer'
  select.disabled = connect.disabled = true
  disconnect.disabled = false
  term.reset()
  status.textContent = 'Connecting…'
  socket.addEventListener('message', event => {
    if (event.data === 'ready') {
      ready = true
      term.options.disableStdin = false
      status.textContent = 'Connected to ' + select.value
      fit()
      socket.send(JSON.stringify({ cols: term.cols, rows: term.rows }))
      term.focus()
    } else if (ready && event.data instanceof ArrayBuffer) {
      term.write(new Uint8Array(event.data))
    }
  })
  socket.addEventListener('close', () => {
    status.textContent = ready ? 'Session ended.' : 'Connection refused or container unavailable.'
    ready = false
    term.options.disableStdin = true
    socket = undefined
    select.disabled = connect.disabled = false
    disconnect.disabled = true
  })
})
disconnect.addEventListener('click', () => socket?.close())

fetch('/api/containers', { cache: 'no-store' }).then(async response => {
  if (!response.ok) throw new Error('Inventory unavailable')
  const names = await response.json()
  const container = new URLSearchParams(location.search).get('container')
  if (container !== null) {
    if (!names.includes(container)) {
      status.textContent = 'The requested container is unavailable.'
      return
    }
    select.add(new Option(container, container, true, true))
  } else {
    for (const name of names) select.add(new Option(name, name))
  }
  status.textContent = names.length ? 'Choose a container to start a session.' : 'No allowed running containers.'
  select.disabled = connect.disabled = !names.length
}).catch(() => {
  status.textContent = 'Could not load the container inventory.'
})
