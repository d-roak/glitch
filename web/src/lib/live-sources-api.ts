const venueStates = ["disabled", "connecting", "live", "degraded", "blocked"] as const
const streamStates = ["connecting", "live", "reconnecting", "blocked", "stopped", "budget_exhausted"] as const

type Counters = {
  blocked_reason: string | null
  last_message_ms: number | null
  latency_ms: number | null
  reconnect_count: number
  gap_count: number
}

export type Stream = Counters & {
  instrument: string
  state: (typeof streamStates)[number]
  records: number
  books: number
}

export type Source = Counters & {
  venue: string
  state: (typeof venueStates)[number]
  instruments: string[]
  requires_terms: boolean
  terms_accepted: boolean
  retention_hours: number
  payload_bytes_per_stream: number
  streams: Stream[]
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}

function count(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0
}

function positiveInteger(value: unknown): value is number {
  return count(value) && value > 0
}

function nullableInteger(value: unknown): boolean {
  return value === null || (typeof value === "number" && Number.isSafeInteger(value))
}

// A blocked state always names its reason; every other state carries none.
function hasCounters(row: Record<string, unknown>): boolean {
  return (row.state === "blocked"
    ? typeof row.blocked_reason === "string" && row.blocked_reason.length > 0
    : row.blocked_reason === null)
    && nullableInteger(row.last_message_ms) && nullableInteger(row.latency_ms)
    && count(row.reconnect_count) && count(row.gap_count)
}

function isStream(row: unknown): row is Stream {
  return isObject(row)
    && typeof row.instrument === "string"
    && streamStates.includes(row.state as Stream["state"])
    && hasCounters(row) && count(row.records) && count(row.books)
}

function isSource(row: unknown): row is Source {
  return isObject(row)
    && typeof row.venue === "string"
    && venueStates.includes(row.state as Source["state"])
    && hasCounters(row)
    && Array.isArray(row.instruments) && row.instruments.every(item => typeof item === "string")
    && typeof row.requires_terms === "boolean"
    && typeof row.terms_accepted === "boolean"
    && positiveInteger(row.retention_hours)
    && positiveInteger(row.payload_bytes_per_stream)
    && Array.isArray(row.streams) && row.streams.every(isStream)
}

export async function readLiveSources(path: string, signal: AbortSignal): Promise<{ venues: Source[]; mock: boolean }> {
  const response = await fetch(path, { signal })
  if (!response.ok) throw new Error(`Request failed (HTTP ${response.status}).`)
  const body: unknown = await response.json()
  if (!isObject(body) || typeof body.mock !== "boolean" || !Array.isArray(body.venues) || !body.venues.every(isSource)) {
    throw new Error("Invalid live source status response.")
  }
  return { venues: body.venues, mock: body.mock }
}
