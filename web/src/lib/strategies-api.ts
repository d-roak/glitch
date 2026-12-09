import { isAssetClass, type AssetClass } from "./asset-class.ts"
export type Id = string | number
export type RunState = "queued" | "running" | "done" | "failed" | "cancelled"

export interface HypothesisDraft {
  id: string
  revision: number
  hypothesis: string
  rationale: string
  failure_mode: string
}

export type HypothesisFields = Pick<HypothesisDraft, "hypothesis" | "rationale" | "failure_mode">

export interface RunNote {
  id: string
  body: string
  created_at: number
}

export interface Strategy {
  id: string
  name: string
  version: string
  read_only: boolean
}

export interface StrategyDetail extends Strategy {
  versions: string[]
  source: string
}

export interface BacktestArchive {
  id: string
  class?: AssetClass
  start: number
  end: number
  ranges: [number, number][]
}

export interface BacktestInput {
  version: string
  feed_id: string
  start: number
  end: number
  fee_bps: number
  params: Record<string, unknown> | null
}

export interface RunEntry {
  id: Id
  state: RunState
  trial_number: number
  mock: boolean
}

export interface Point {
  t: string | number
  v: string | number
}

export interface PerformanceMetric {
  key: string
  label: string
  value: number | null
  unit: "percent" | "ratio"
  score: number | null
  bound_low: number
  bound_high: number
  reason: string | null
}

export interface Backtest extends Omit<RunEntry, "id"> {
  error: string | null
  log: string | string[]
  live_eligible: false
  strategy_sha256: string | null
  data_sha256: string | null
  summary: { net_return: string | number; max_drawdown: string | number; trades: number; sharpe: string | number | null; metrics?: PerformanceMetric[] } | null
  equity: Point[]
  drawdown: Point[]
  fills: Record<string, unknown>[]
}

export const activeRun = (state: RunState) => state === "queued" || state === "running"

export function strategyPath(path: string) {
  const match = /^\/strategies(?:\/([^/]+))?\/?$/.exec(path)
  if (!match) return undefined
  return match[1] ? strategyId(match[1]) ? match[1] : undefined : null
}

export const strategyHref = (id: Id) => `/strategies/${encodeURIComponent(id)}`

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}

function identifier(value: unknown): value is Id {
  return (typeof value === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(value))
    || (typeof value === "number" && Number.isSafeInteger(value) && value > 0)
}

function positive(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0
}

function strategyId(value: unknown): value is string {
  return typeof value === "string" && /^[a-z0-9-]{1,80}$/.test(value)
}

function version(value: unknown): value is string {
  return typeof value === "string" && /^[a-f0-9]{64}$/.test(value)
}

function strategy(value: unknown): value is Strategy {
  return record(value) && strategyId(value.id) && typeof value.name === "string"
    && version(value.version) && typeof value.read_only === "boolean"
}

function detail(value: unknown): StrategyDetail {
  if (!strategy(value) || !record(value) || typeof value.source !== "string"
    || !Array.isArray(value.versions) || !value.versions.every(version)
    || !value.versions.includes(value.version)) invalid("strategy detail")
  return { ...value, source: value.source, versions: value.versions }
}

const states = ["queued", "running", "done", "failed", "cancelled"]
function runFields(value: Record<string, unknown>) {
  return typeof value.state === "string" && states.includes(value.state)
    && positive(value.trial_number) && typeof value.mock === "boolean"
}

function numeric(value: unknown): value is number | string {
  return (typeof value === "number" || (typeof value === "string" && value.trim() !== ""))
    && Number.isFinite(Number(value))
}

function point(value: unknown): value is Point {
  return record(value) && (typeof value.t === "string" || numeric(value.t)) && numeric(value.v)
}

function finite(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value)
}

function metric(value: unknown): value is PerformanceMetric {
  return record(value) && typeof value.key === "string" && value.key.length > 0
    && typeof value.label === "string" && value.label.length > 0
    && (value.unit === "percent" || value.unit === "ratio")
    && finite(value.bound_low) && finite(value.bound_high) && value.bound_low < value.bound_high
    && (value.value === null
      ? value.score === null && typeof value.reason === "string" && value.reason.length > 0
      : finite(value.value) && finite(value.score) && value.score >= 0 && value.score <= 1 && value.reason === null)
}

function summary(value: unknown): value is Backtest["summary"] {
  return value === null || (record(value) && numeric(value.net_return) && numeric(value.max_drawdown)
    && typeof value.trades === "number" && Number.isSafeInteger(value.trades) && value.trades >= 0
    && (value.sharpe === null || numeric(value.sharpe))
    && (value.metrics === undefined || (Array.isArray(value.metrics) && value.metrics.every(metric)
      && new Set(value.metrics.map(item => item.key)).size === value.metrics.length)))
}

function backtest(value: unknown): value is Backtest {
  return record(value) && runFields(value) && value.live_eligible === false
    && [value.error, value.strategy_sha256, value.data_sha256].every(field => field === null || typeof field === "string")
    && (typeof value.log === "string" || (Array.isArray(value.log) && value.log.every(line => typeof line === "string")))
    && summary(value.summary)
    && Array.isArray(value.equity) && value.equity.every(point)
    && Array.isArray(value.drawdown) && value.drawdown.every(point)
    && Array.isArray(value.fills) && value.fills.every(record)
}

function invalid(field: string): never {
  throw new Error(`Strategy API returned an invalid ${field} response.`)
}

function entries(value: unknown, key: string): unknown[] {
  const list = record(value) ? value[key] : value
  if (!Array.isArray(list)) invalid(key)
  return list
}

const hourMs = 3_600_000

function utcHour(text: string) {
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:00$/.test(text)) return NaN
  const date = new Date(`${text}:00Z`)
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 16) === text ? date.getTime() : NaN
}

export function parseBacktest(savedVersion: string, form: FormData, now = Date.now()): BacktestInput {
  const text = (key: string) => String(form.get(key) ?? "").trim()
  const feed_id = text("feed_id")
  const start = utcHour(text("start"))
  const end = utcHour(text("end"))
  const fee = text("fee_bps")
  const fee_bps = Number(fee)
  if (!version(savedVersion) || !strategyId(feed_id)) throw new Error("Choose a saved version and hourly candle feed.")
  if (!Number.isFinite(start) || !Number.isFinite(end) || start < 0 || end > now || end - start < 2 * hourMs || end - start > 512 * hourMs) {
    throw new Error("Choose 2 to 512 whole UTC hours from 1970 onward, ending in the past.")
  }
  if (!fee || !Number.isFinite(fee_bps) || fee_bps < 0 || fee_bps >= 10_000) throw new Error("Enter a fee of 0 or more and below 10,000 basis points.")
  let params: unknown
  try { params = JSON.parse(text("params")) } catch { throw new Error("Enter valid JSON for Python parameters.") }
  if (!record(params) && params !== null) throw new Error("Python parameters must be a JSON object or null.")
  if (new TextEncoder().encode(JSON.stringify(params)).length > 4096) throw new Error("Python parameters must fit in 4,096 bytes.")
  return { version: savedVersion, feed_id, start, end, fee_bps, params }
}

export function createStrategiesClient(fetcher: typeof fetch = (...args) => fetch(...args)) {
  function segment(id: Id) {
    if (!identifier(id)) throw new Error("Invalid strategy or backtest ID.")
    return encodeURIComponent(id)
  }
  async function request(path: string, method = "GET", data?: object, signal?: AbortSignal): Promise<unknown> {
    const response = await fetcher(`/api${path}`, {
      method, redirect: "error", cache: "no-store", signal,
      ...(data === undefined ? {} : { headers: { "Content-Type": "application/json" }, body: JSON.stringify(data) }),
    })
    if (!response.ok) {
      const error: unknown = await response.json().catch(() => null)
      throw new Error(record(error) && typeof error.error === "string"
        ? error.error : `Strategy API request failed (HTTP ${response.status}).`)
    }
    return response.json().catch(() => invalid("JSON"))
  }

  return {
    async list() {
      const list = entries(await request("/strategies"), "strategies")
      if (!list.every(strategy)) invalid("strategy list")
      return list
    },
    async ideas(signal: AbortSignal) {
      const ideas = entries(await request("/strategies/ideas", "GET", undefined, signal), "ideas")
      if (!ideas.every((idea): idea is HypothesisDraft =>
        record(idea) && typeof idea.id === "string" && positive(idea.revision)
        && typeof idea.hypothesis === "string" && typeof idea.rationale === "string"
        && typeof idea.failure_mode === "string",
      )) invalid("hypothesis drafts")
      return ideas
    },
    async saveIdea(fields: HypothesisFields, draft?: HypothesisDraft) {
      if (draft) {
        await request(`/strategies/ideas/${segment(draft.id)}`, "PUT", { ...fields, revision: draft.revision })
      } else {
        await request("/strategies/ideas", "POST", fields)
      }
    },
    async notes(id: Id, signal: AbortSignal) {
      const notes = entries(await request(`/backtests/${segment(id)}/notes`, "GET", undefined, signal), "notes")
      if (!notes.every((note): note is RunNote =>
        record(note) && typeof note.id === "string" && typeof note.body === "string" && positive(note.created_at),
      )) invalid("run notes")
      return notes
    },
    async addNote(id: Id, body: string) {
      await request(`/backtests/${segment(id)}/notes`, "POST", { body })
    },
    async create(name: string, source: string) {
      return detail(await request("/strategies", "POST", { name, source })).id
    },
    async detail(id: string) {
      return detail(await request(`/strategies/${segment(id)}`))
    },
    async save(id: string, source: string) {
      return detail(await request(`/strategies/${segment(id)}`, "PUT", { source }))
    },
    async remove(id: string) {
      const result = await request(`/strategies/${segment(id)}`, "DELETE")
      if (!record(result) || result.deleted !== true) invalid("archive receipt")
    },
    async archives() {
      const result = await request("/backtests/archives")
      if (!record(result) || typeof result.mock !== "boolean") invalid("backtest archives")
      const archives = entries(result, "archives")
      if (!archives.every((archive): archive is BacktestArchive =>
        record(archive) && strategyId(archive.id) && (archive.class === undefined || isAssetClass(archive.class)) && Number.isSafeInteger(archive.start)
        && Number.isSafeInteger(archive.end) && Array.isArray(archive.ranges)
        && archive.ranges.every(range => Array.isArray(range) && range.length === 2 && range.every(Number.isSafeInteger)),
      )) invalid("backtest archives")
      return { mock: result.mock, archives }
    },
    async start(id: string, input: BacktestInput) {
      const result = await request(`/strategies/${segment(id)}/backtests`, "POST", input)
      if (!record(result) || !positive(result.backtest_id)) invalid("backtest receipt")
      return result.backtest_id
    },
    async runs(id: string): Promise<RunEntry[]> {
      const runs: RunEntry[] = []
      let before: number | null = null
      do {
        const result = await request(`/backtests?strategy_id=${segment(id)}${before === null ? "" : `&before=${before}`}`)
        if (!record(result) || (result.next_before !== null && !positive(result.next_before))) invalid("backtest list")
        const page = entries(result, "backtests")
        for (const value of page) {
          if (!record(value) || !runFields(value) || !positive(value.backtest_id)) invalid("backtest list")
          runs.push({ id: value.backtest_id, state: value.state, trial_number: value.trial_number, mock: value.mock } as RunEntry)
        }
        const next = result.next_before
        if (next !== null && (!page.length || (before !== null && next >= before))) invalid("backtest cursor")
        before = next
      } while (before !== null)
      return runs
    },
    async run(id: Id) {
      const result = await request(`/backtests/${segment(id)}`)
      if (!backtest(result)) invalid("backtest")
      return result
    },
    async cancel(id: Id) {
      const result = await request(`/backtests/${segment(id)}/cancel`, "POST")
      if (record(result) && result.cancelled === true) return "cancelled"
      if (record(result) && result.cancel_requested === true) return "requested"
      invalid("cancellation receipt")
    },
  }
}
