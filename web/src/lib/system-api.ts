export const systemRoutes = {
  "/system/containers": "Containers",
  "/system/logs": "Logs",
  "/system/terminal": "Terminal",
} as const

export type SystemRoute = keyof typeof systemRoutes
export type SystemRow = Record<string, unknown>
export interface LogPage {
  lines: string[]
  cursor: string | null
  truncated: boolean
  status?: "complete" | "more" | "limit"
}

export function systemPath(path: string): SystemRoute | undefined {
  const clean = path.replace(/\/$/, "")
  if (clean === "/system") return "/system/containers"
  return Object.hasOwn(systemRoutes, clean) ? clean as SystemRoute : undefined
}

export class SystemError extends Error {
  readonly status: number

  constructor(status: number) {
    super(status === 401 || status === 403
      ? "Administrator access is required. Sign in through the admin gateway and try again."
      : status === 404 || status === 502 || status === 503
        ? "The container service is unavailable. Check the admin gateway configuration and try again."
        : `The container service returned HTTP ${status}.`)
    this.status = status
  }
}

export function systemRecord(data: unknown): SystemRow {
  if (typeof data !== "object" || data === null || Array.isArray(data)) {
    throw new Error("The container service returned an unexpected response.")
  }
  return data as SystemRow
}

export function systemRows(data: unknown, key: string): SystemRow[] {
  const rows = Array.isArray(data) ? data : systemRecord(data)[key]
  if (!Array.isArray(rows)) throw new Error("The container service returned an unexpected inventory.")
  return rows.map(systemRecord)
}

const maxLogCharacters = 2_000_000

export function visibleLogLines(lines: string[]): string[] {
  let remaining = maxLogCharacters
  const retained = []
  for (const line of lines.slice(-500).reverse()) {
    if (line.length + 1 > remaining) break
    retained.push(line)
    remaining -= line.length + 1
  }
  return retained.reverse()
}

function logPage(data: unknown): LogPage {
  const { lines, cursor, truncated, status } = systemRecord(data)
  if (!Array.isArray(lines) || !lines.every(line => typeof line === "string" && line.length < maxLogCharacters)
    || !(cursor === null || (typeof cursor === "string" && cursor.length > 0))
    || !(truncated === undefined || typeof truncated === "boolean")
    || !(status === undefined || status === "complete" || status === "more" || status === "limit")) {
    throw new Error("The container service returned an unexpected log page.")
  }
  return { lines, cursor, truncated: truncated === true, status }
}

export function containerNames(data: unknown): string[] {
  return [...new Set(systemRows(data, "containers").map(row => row.name)
    .filter((name): name is string => typeof name === "string" && /^[a-zA-Z0-9][a-zA-Z0-9_.-]*$/.test(name)))].sort()
}

export interface LogQuery {
  container: string
  since: string
  q: string
}

export function terminalUrl(data: unknown, dashboardOrigin: string): string | null {
  const { configured, url } = systemRecord(data)
  if (configured === false) return null
  if (configured === true && typeof url === "string") {
    const target = URL.canParse(url) ? new URL(url) : null
    if (target && target.protocol === "https:" && target.hostname.replace(/\.+$/, "") !== new URL(dashboardOrigin).hostname.replace(/\.+$/, "")
      && !target.username && !target.password) return target.href
  }
  throw new Error("The configured terminal must use an HTTPS URL on a separate origin.")
}

function logPath(query: LogQuery, cursor: string | null, follow = false) {
  if (!/^[a-zA-Z0-9][a-zA-Z0-9_.-]*$/.test(query.container)) throw new Error("Select an available container.")
  const params = new URLSearchParams({ source: `container:${query.container}`, since: query.since, q: query.q, limit: "500" })
  if (cursor !== null) params.set("cursor", cursor)
  if (follow) params.set("follow", "1")
  return `logs?${params}`
}

export function createSystemClient(request = fetch) {
  async function get(path: string, signal: AbortSignal, accept = "application/json") {
    const response = await request(`/api/system/${path}`, {
      headers: { Accept: accept }, cache: "no-store", credentials: "same-origin", redirect: "error", signal,
    })
    if (!response.ok) throw new SystemError(response.status)
    if (!response.headers.get("content-type")?.toLowerCase().startsWith(accept)) {
      throw new Error("The admin gateway returned an unexpected response.")
    }
    return response
  }

  async function json(path: string, signal: AbortSignal): Promise<unknown> {
    return (await get(path, signal)).json()
  }

  return {
    json,
    async logs(query: LogQuery, cursor: string | null, signal: AbortSignal) {
      return logPage(await json(logPath(query, cursor), signal))
    },
    async follow(query: LogQuery, cursor: string, signal: AbortSignal, onPage: (page: LogPage) => void) {
      const response = await get(logPath(query, cursor, true), signal, "text/event-stream")
      const reader = response.body?.pipeThrough(new TextDecoderStream()).getReader()
      if (!reader) throw new Error("The log stream has no body.")

      let pending = ""
      let data = ""
      let event = ""
      try {
        while (!signal.aborted) {
          const { value, done } = await reader.read()
          if (done) break
          pending += value
          let end = pending.indexOf("\n")
          while (end !== -1) {
            const line = pending.slice(0, end).replace(/\r$/, "")
            pending = pending.slice(end + 1)
            if (line === "") {
              if (data) {
                const page = logPage(JSON.parse(data))
                onPage(page)
                if (event === "end") {
                  if (!page.status) throw new Error("The log stream did not report its outcome.")
                  return page.status
                }
              }
              data = ""
              event = ""
            } else if (line.startsWith("event:")) {
              event = line.slice(6).trim()
            } else if (line.startsWith("data:")) {
              data += line.slice(5).replace(/^ /, "") + "\n"
            }
            if (line.length + data.length > maxLogCharacters) throw new Error("A log stream event exceeded the display limit.")
            end = pending.indexOf("\n")
          }
          if (pending.length + data.length > maxLogCharacters) throw new Error("A log stream event exceeded the display limit.")
        }
        if (!signal.aborted) throw new Error("The log stream disconnected before completing its window.")
      } finally {
        await reader.cancel().catch(() => undefined)
        reader.releaseLock()
      }
    },
  }
}
