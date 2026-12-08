export type Id = string | number
export type RunState = "queued" | "running" | "done" | "failed" | "cancelled"

export interface Strategy {
  id: Id
  name: string
}

export interface Version {
  version: number
  source?: string
}

export interface StrategyDetail extends Strategy {
  versions: Version[]
  source?: string
  version?: number
}

export interface BacktestInput {
  version: number
  feed_id: string
  start: string
  end: string
  fee_bps: number
  params: Record<string, unknown>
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

export interface Backtest extends Omit<RunEntry, "id"> {
  error: string | null
  log: string | string[]
  live_eligible: false
  strategy_sha256: string | null
  data_sha256: string | null
  summary: { net_return: string | number; max_drawdown: string | number; trades: number; sharpe: string | number | null } | null
  equity: Point[]
  drawdown: Point[]
  fills: Record<string, unknown>[]
}

export const activeRun = (state: RunState) => state === "queued" || state === "running"

export function strategyPath(path: string) {
  const match = /^\/strategies(?:\/([^/]+))?\/?$/.exec(path)
  if (!match) return undefined
  return match[1] ? identifier(match[1]) ? match[1] : undefined : null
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

function strategy(value: unknown): value is Strategy {
  return record(value) && identifier(value.id) && typeof value.name === "string"
}

function version(value: unknown): value is Version {
  return record(value) && positive(value.version) && (value.source === undefined || typeof value.source === "string")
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

function summary(value: unknown): value is Backtest["summary"] {
  return value === null || (record(value) && numeric(value.net_return) && numeric(value.max_drawdown)
    && typeof value.trades === "number" && Number.isSafeInteger(value.trades) && value.trades >= 0
    && (value.sharpe === null || numeric(value.sharpe)))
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

function dateOnly(text: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(text)) return false
  const date = new Date(text)
  return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === text
}

export function parseBacktest(version: number, form: FormData): BacktestInput {
  const text = (key: string) => String(form.get(key) ?? "").trim()
  const feed_id = text("feed_id")
  const start = text("start")
  const end = text("end")
  const fee = text("fee_bps")
  const fee_bps = Number(fee)
  if (!positive(version) || !feed_id) throw new Error("Choose a saved version and hourly candle feed.")
  if (!dateOnly(start) || !dateOnly(end) || start >= end) throw new Error("Choose an end date after the start date.")
  if (!fee || !Number.isFinite(fee_bps) || fee_bps < 0) throw new Error("Enter a nonnegative fee in basis points.")
  let params: unknown
  try { params = JSON.parse(text("params")) } catch { throw new Error("Enter valid JSON for Python parameters.") }
  if (!record(params)) throw new Error("Python parameters must be a JSON object.")
  return { version, feed_id, start, end, fee_bps, params }
}

export function createStrategiesClient(fetcher: typeof fetch = (...args) => fetch(...args)) {
  function segment(id: Id) {
    if (!identifier(id)) throw new Error("Invalid strategy or backtest ID.")
    return encodeURIComponent(id)
  }
  async function request(path: string, method = "GET", data?: object): Promise<unknown> {
    const response = await fetcher(`/api${path}`, {
      method, redirect: "error", cache: "no-store",
      ...(data === undefined ? {} : { headers: { "Content-Type": "application/json" }, body: JSON.stringify(data) }),
    })
    if (!response.ok) {
      const error: unknown = await response.json().catch(() => null)
      throw new Error(record(error) && typeof error.error === "string"
        ? error.error : `Strategy API request failed (HTTP ${response.status}).`)
    }
    if (method === "DELETE" || method === "PUT" || path.endsWith("/cancel")) return
    return response.json().catch(() => invalid("JSON"))
  }

  return {
    async list() {
      const list = entries(await request("/strategies"), "strategies")
      if (!list.every(strategy)) invalid("strategy list")
      return list
    },
    async create(name: string, source: string) {
      const result = await request("/strategies", "POST", { name, source })
      if (!record(result)) invalid("created strategy")
      const id = result.strategy_id ?? result.id
      if (!identifier(id)) invalid("created strategy")
      return id
    },
    async detail(id: Id): Promise<StrategyDetail> {
      const result = await request(`/strategies/${segment(id)}`)
      if (!strategy(result) || !record(result) || !Array.isArray(result.versions) || !result.versions.every(version)
        || (result.source !== undefined && typeof result.source !== "string")
        || (result.version !== undefined && !positive(result.version))) invalid("strategy detail")
      const { id: strategyId, name, versions, source, version: latest } = result
      return { id: strategyId, name, versions, source, version: latest }
    },
    async save(id: Id, source: string) {
      await request(`/strategies/${segment(id)}`, "PUT", { source })
    },
    async remove(id: Id) {
      await request(`/strategies/${segment(id)}`, "DELETE")
    },
    async start(id: Id, input: BacktestInput) {
      const result = await request(`/strategies/${segment(id)}/backtests`, "POST", input)
      if (!record(result) || !identifier(result.backtest_id)) invalid("backtest receipt")
      return result.backtest_id
    },
    async runs(id: Id): Promise<RunEntry[]> {
      return entries(await request(`/backtests?strategy_id=${segment(id)}`), "backtests").map(value => {
        if (!record(value) || !runFields(value)) invalid("backtest list")
        const id = value.backtest_id ?? value.id
        if (!identifier(id)) invalid("backtest list")
        return { id, state: value.state, trial_number: value.trial_number, mock: value.mock } as RunEntry
      })
    },
    async run(id: Id) {
      const result = await request(`/backtests/${segment(id)}`)
      if (!backtest(result)) invalid("backtest")
      return result
    },
    async cancel(id: Id) {
      await request(`/backtests/${segment(id)}/cancel`, "POST")
    },
  }
}
