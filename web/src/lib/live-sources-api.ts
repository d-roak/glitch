type Source = {
  venue: string
  state: "disabled" | "blocked"
  blocked_reason: string | null
  instruments: string[]
  requires_terms: boolean
  retention_hours: number
  payload_bytes_per_stream: number
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}

function positiveInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0
}

function isSource(row: unknown): row is Source {
  return isObject(row)
    && typeof row.venue === "string"
    && (row.state === "disabled" ? row.blocked_reason === null
      : row.state === "blocked" && typeof row.blocked_reason === "string" && row.blocked_reason.length > 0)
    && Array.isArray(row.instruments) && row.instruments.every(item => typeof item === "string")
    && typeof row.requires_terms === "boolean"
    && positiveInteger(row.retention_hours)
    && positiveInteger(row.payload_bytes_per_stream)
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
