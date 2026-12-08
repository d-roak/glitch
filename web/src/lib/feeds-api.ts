import { createDemoFeeds } from "./feeds-demo.ts"

export type FeedStatus = "complete" | "partial" | "syncing" | "empty" | "failed" | "no-fetcher" | "retention-limited" | "stale"
export type FollowState = "live" | "lagging" | "stalled" | "not following" | "n/a"

export interface Fraction {
  numerator: number
  denominator: number
}

export interface Job {
  id: number
  feed: string
  period: string
  state: "queued" | "running" | "done" | "failed" | "cancelled"
  buckets_done: number
  buckets_total: number
  error: string | null
  cancel_requested?: boolean
  scheduled_bucket_end_ms?: number | null
  created_at: number
  started_at: number | null
  finished_at: number | null
}

export interface FeedSummary {
  feed: {
    id: string
    source: string
    venue: string
    instrument: string
    dataset: "candles" | "ticks" | "snapshots"
    interval_minutes: number
    start: string
    fetcher: string | null
    parent: string | null
    endpoint?: string
  }
  builtin?: boolean
  enabled?: boolean
  following?: boolean
  follow_state: FollowState
  last_bucket_end: number | null
  data_age_seconds: number | null
  lag_intervals: number | null
  ingest_latency_p50_ms: number | null
  ingest_latency_p95_ms: number | null
  source_rtt_ms: number | null
  clock_skew: boolean

}

export interface DatasetSummary extends FeedSummary {
  dataset_id: string
  period: string
  status: FeedStatus
  live_eligible: false
  sync_period_allowed?: boolean
  covered_count?: number
  expected_count?: number
  covered_fraction?: Fraction | null
  error?: string
}

interface HistoryPoint {
  at_ms: number
  ingest_latency_ms: number | null
  data_age_seconds: number
}

export interface FeedDetail extends FeedSummary {
  jobs: Job[]
  history?: HistoryPoint[]
}

export interface DatasetDetail extends DatasetSummary, FeedDetail {
  gapRanges?: { start: number; end: number }[]
  buckets?: { expected: number[]; covered: number[]; gaps: number[] }
  quarantine_reasons?: string[]
}

export interface HealthEntry {
  id: string
  follow_state: "lagging" | "stalled"
  data_age_seconds: number | null
}

export interface FeedList {
  datasets: DatasetSummary[]
  mock: boolean
  rangeStart: string | null
  rangeEnd: string | null
  presets: { label: string; from: string }[]
}

interface JobList {
  mock?: boolean
  jobs: Job[]
  cancelDisabledReason: string | null
  cancelRunning: boolean
}

export interface Connector {
  kind: string
  label: string
  endpoint: string
  terms_notice: { version: string; text: string; url: string } | null
  params_schema: {
    properties: {
      id: { pattern: string }
      instrument: ({ enum: string[] } | { pattern: string; placeholder?: string }) & { title?: string }
      endpoint?: { format: "uri" }
      interval_minutes: { enum: number[] }
      start: { minimum_date: string }
    }
  }
}

export interface CreateFeed {
  id: string
  connector: string
  instrument: string
  interval_minutes: number
  start: string
  terms_acceptance?: string
  endpoint?: string
}

interface SyncResult {
  job_id: number
}

const noCancel = "Cancellation is unavailable in the feed API."

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}

function isFeed(value: unknown): value is FeedSummary {
  if (!record(value) || !record(value.feed)) return false
  const { feed, follow_state, live_eligible } = value
  return typeof feed.id === "string" && /^[a-z0-9-]{1,80}$/.test(feed.id)
    && [feed.venue, feed.instrument, feed.source, feed.dataset, feed.start].every((field) => typeof field === "string")
    && (feed.endpoint === undefined || typeof feed.endpoint === "string")
    && typeof feed.interval_minutes === "number" && feed.interval_minutes > 0
    && (feed.fetcher === null || typeof feed.fetcher === "string")
    && live_eligible === false
    && ["live", "lagging", "stalled", "not following", "n/a"].includes(String(follow_state))
}

function isDataset(value: unknown): value is DatasetSummary {
  if (!record(value) || !isFeed(value)) return false
  return value.dataset_id === value.feed.id && typeof value.period === "string"
    && ["complete", "partial", "syncing", "empty", "failed", "no-fetcher", "retention-limited", "stale"].includes(String(value.status))
}

function isConnector(value: unknown): value is Connector {
  if (!record(value) || typeof value.kind !== "string" || typeof value.label !== "string"
    || typeof value.endpoint !== "string"
    || !record(value.params_schema) || !record(value.params_schema.properties)) return false
  const terms = value.terms_notice
  if (terms !== null && (!record(terms)
    || typeof terms.version !== "string" || typeof terms.text !== "string"
    || typeof terms.url !== "string" || !terms.url.startsWith("https://"))) return false
  const { id, instrument, interval_minutes, start, endpoint } = value.params_schema.properties
  return record(id) && typeof id.pattern === "string"
    && record(instrument) && (instrument.title === undefined || typeof instrument.title === "string")
    && (instrument.placeholder === undefined || typeof instrument.placeholder === "string")
    && (endpoint === undefined || (record(endpoint) && endpoint.format === "uri"))
    && (typeof instrument.pattern === "string"
      || (Array.isArray(instrument.enum) && instrument.enum.every(item => typeof item === "string")))
    && record(interval_minutes) && Array.isArray(interval_minutes.enum) && interval_minutes.enum.every(Number.isSafeInteger)
    && record(start) && typeof start.minimum_date === "string"
}

function isHistory(value: unknown): value is HistoryPoint[] {
  const nonnegativeInteger = (input: unknown): input is number =>
    typeof input === "number" && Number.isSafeInteger(input) && input >= 0
  let previous = -1
  if (!Array.isArray(value)) return false
  for (const point of value) {
    if (!record(point) || !nonnegativeInteger(point.at_ms) || point.at_ms <= previous
      || point.at_ms > 8.64e15 || !nonnegativeInteger(point.data_age_seconds)
      || (point.ingest_latency_ms !== null && !nonnegativeInteger(point.ingest_latency_ms))) {
      return false
    }
    previous = point.at_ms
  }
  return true
}

function isJob(value: unknown): value is Job {
  return record(value)
    && typeof value.id === "number" && Number.isSafeInteger(value.id)
    && typeof value.feed === "string" && typeof value.period === "string"
    && typeof value.buckets_done === "number" && typeof value.buckets_total === "number"
    && ["queued", "running", "done", "failed", "cancelled"].includes(String(value.state))
}

function isHealth(value: unknown): value is HealthEntry {
  return record(value) && typeof value.id === "string"
    && (value.follow_state === "lagging" || value.follow_state === "stalled")
    && (typeof value.data_age_seconds === "number" || value.data_age_seconds === null)
}

async function body(response: Response): Promise<unknown> {
  if (!response.ok) {
    // Keep an HTTP error visible even when the server does not send JSON.
    const error: unknown = await response.json().catch(() => null)
    if (record(error) && typeof error.error === "string") {
      throw new Error(error.error)
    }
    throw new Error(`Feed API request failed (HTTP ${response.status})`)
  }
  return response.json().catch(() => {
    throw new Error("Feed API returned invalid JSON")
  })
}

function listOf<T>(value: unknown, key: "feeds" | "datasets" | "jobs" | "connectors", accepts: (entry: unknown) => entry is T): T[] {
  if (!record(value) || !Array.isArray(value[key]) || !value[key].every(accepts)) {
    throw new Error(`Feed API returned an invalid ${key} list`)
  }
  return value[key] as T[]
}

function periodQuery(period: string) {
  if (!/^(?:(?:19[7-9][0-9]|[2-9][0-9]{3})-(?:0[1-9]|1[0-2])|\d{4}-\d{2}-\d{2}\.\.\d{4}-\d{2}-\d{2})$/.test(period)) {
    throw new Error("Choose a UTC month or date range")
  }
  return `?period=${period}`
}

function feedPath(id: string) {
  if (!/^[a-z0-9-]{1,80}$/.test(id)) {
    throw new Error("Invalid feed ID")
  }
  return `/api/feeds/${id}`
}

export function createFeedsClient(fetcher: typeof fetch = (...args) => fetch(...args), now = Date.now) {
  const request = (path: string, init?: RequestInit) =>
    fetcher(path, { redirect: "error", cache: "no-store", ...init })

  async function write(path: string, method: "POST" | "PATCH" | "DELETE", input?: CreateFeed | { enabled: boolean } | { endpoint: string } | { following: boolean }) {
    await body(await request(path, typeof input === "undefined" ? { method } : {
      method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(input),
    }))
  }

  async function liveResponse(response: Response) {
    const value = await body(response)
    return { feeds: listOf(value, "feeds", isFeed), mock: record(value) && value.mock === true }
  }

  const api = {
    async connectors() {
      return listOf(await body(await request("/api/connectors")), "connectors", isConnector)
    },
    create: (input: CreateFeed) => write("/api/feeds", "POST", input),
    async testEndpoint(input: CreateFeed): Promise<Record<string, unknown>[]> {
      const result = await body(await request("/api/connectors/test", {
        method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(input),
      }))
      if (!record(result) || result.mock !== true || !Array.isArray(result.rows) || !result.rows.every(record)) {
        throw new Error("Feed API returned an invalid mock sample")
      }
      return result.rows
    },
    setEndpoint: (id: string, endpoint: string) => write(feedPath(id), "PATCH", { endpoint }),
    setFollowing: (id: string, following: boolean) => write(`${feedPath(id)}/follow`, "PATCH", { following }),
    setEnabled: (id: string, enabled: boolean) => write(feedPath(id), "PATCH", { enabled }),
    remove: (id: string) => write(feedPath(id), "DELETE"),
    async live() {
      return liveResponse(await request("/api/feeds"))
    },
    async liveDetail(id: string): Promise<FeedDetail> {
      const result = await body(await request(feedPath(id)))
      if (!record(result) || !isFeed(result)) throw new Error("Feed API returned invalid feed detail")
      const { history } = result
      if (history !== undefined && !isHistory(history)) throw new Error("Feed API returned invalid feed history")
      return { ...result, history, jobs: listOf(result, "jobs", isJob) }
    },
    async list(period: string): Promise<FeedList> {
      const value = await body(await request(`/api/datasets${periodQuery(period)}`))
      return {
        datasets: listOf(value, "datasets", isDataset),
        mock: record(value) && value.mock === true,
        rangeStart: record(value) && typeof value.range_start === "string" ? value.range_start : null,
        rangeEnd: record(value) && typeof value.range_end === "string" ? value.range_end : null,
        presets: record(value) && Array.isArray(value.presets)
          ? value.presets.filter(preset => record(preset) && typeof preset.label === "string" && typeof preset.from === "string")
          : [],
      }
    },
    async detail(id: string, period: string): Promise<DatasetDetail> {
      feedPath(id)
      const result = await body(await request(`/api/datasets/${id}${periodQuery(period)}`))
      if (!isDataset(result)) {
        throw new Error("Feed API returned invalid feed detail")
      }
      const { history, quarantine_reasons } = result as DatasetSummary & { history?: unknown; quarantine_reasons?: unknown }
      if (history !== undefined && !isHistory(history)) {
        throw new Error("Feed API returned invalid feed history")
      }
      if (quarantine_reasons !== undefined && (!Array.isArray(quarantine_reasons)
        || !quarantine_reasons.every(reason => typeof reason === "string"))) {
        throw new Error("Feed API returned invalid quarantine reasons")
      }
      return { ...result, history, quarantine_reasons, jobs: listOf(result, "jobs", isJob) }
    },
    async jobs(): Promise<JobList> {
      const result = await body(await request("/api/jobs"))
      return {
        jobs: listOf(result, "jobs", isJob),
        ...(record(result) && result.mock === true ? { mock: true } : {}),
        cancelDisabledReason: record(result) && result.cancel_queued === true ? null : noCancel,
        cancelRunning: record(result) && result.cancel_running === true,
      }
    },
    async health(): Promise<{ feeds: HealthEntry[] }> {
      return { feeds: listOf(await body(await request("/api/health")), "feeds", isHealth) }
    },
    async sync(id: string, period: string): Promise<SyncResult> {
      feedPath(id)
      periodQuery(period)
      const result = await body(await request("/api/backfills", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ dataset_id: id, period }),
      }))
      if (!record(result) || typeof result.job_id !== "number" || !Number.isSafeInteger(result.job_id) || result.job_id < 1) {
        throw new Error("Feed API returned an invalid job ID")
      }
      return { job_id: result.job_id }
    },
    async cancel(jobId: number): Promise<"cancelled" | "requested"> {
      if (!Number.isSafeInteger(jobId) || jobId < 1) throw new Error("Invalid job ID")
      const result = await body(await request(`/api/jobs/${jobId}/cancel`, { method: "POST" }))
      if (record(result) && result.cancelled === true) return "cancelled"
      if (record(result) && result.cancel_requested === true) return "requested"
      throw new Error("Feed API returned an invalid cancellation receipt")
    },
  }

  async function discover() {
    const response = await request("/api/feeds")
    if (response.status === 404) {
      return { ...createDemoFeeds(now), demo: true as const, canCreateFeed: false }
    }

    const discoveredAt = now()
    let initial: Awaited<ReturnType<typeof liveResponse>> | undefined = await liveResponse(response)
    return {
      ...api, demo: false as const, canCreateFeed: true,
      async live() {
        const first = now() - discoveredAt < 1000 ? initial : undefined
        initial = undefined
        return first ?? api.live()
      },
    }
  }

  // Keep the source stable for this page session so demo job IDs can never
  // become real write targets. Failed discovery can be retried.
  let connection: ReturnType<typeof discover> | undefined
  return {
    ...api,
    connect() {
      return connection ??= discover().catch(error => {
        connection = undefined
        throw error
      })
    },
  }
}
