import type { FunnelReport, RunDetail } from "./lab-evidence.ts"

export const labTitles = {
  "/studies": "Studies",
  "/runs": "Runs",
  "/ledger": "Ledger",
  "/funnel": "Hypothesis funnel",
  "/compare": "Compare",
  "/series-quality": "Series quality",
  "/maker-competition": "Maker competition",
} as const

export type LabPath = keyof typeof labTitles | `/run/${string}`

function isRunPath(path: string): path is `/run/${string}` {
  return /^\/run\/[1-9]\d{0,18}$/.test(path)
}

export function labTitle(path: LabPath) {
  return isRunPath(path) ? `Run ${path.slice("/run/".length)}` : labTitles[path]
}

export function labPath(path: string): LabPath | null {
  const clean = path.replace(/\/$/, "")
  return isRunPath(clean) || Object.hasOwn(labTitles, clean) ? clean as LabPath : null
}

export interface RunSummary {
  id: string
  study: string | null
  strategy_id?: string
  evidence: string
  recorded_trials: number | null
  declared_cells: number | null
  inherited_trials: string
}

export function dashboardEvidenceRuns(runs: RunSummary[], strategyId: string) {
  return runs.filter(run => run.strategy_id === strategyId)
}

export function comparableLabRuns(runs: RunSummary[], id: string) {
  const current = runs.find(run => run.id === id)
  if (current?.strategy_id !== undefined) return dashboardEvidenceRuns(runs, current.strategy_id)
  if (current?.study == null) return current ? [current] : []
  return runs.filter(run => run.strategy_id === undefined && run.study === current.study)
}

export interface LedgerEntry {
  id: string
  created_at_ms: string
  payload_json: string
}

export function declarationTrials(trials: LedgerEntry[], declaration: string) {
  return trials.filter(entry => {
    const payload = JSON.parse(entry.payload_json) as { declaration_sha256?: unknown } | null
    return payload?.declaration_sha256 === declaration
  })
}

export interface Comparison {
  study: string
  metric: string
  sample_unit: string
  selection_adjustment: string
  rows: { id: string; n: number | string; score: string | null; note: string | null }[]
}

export interface MakerReport {
  input_sha256: string
  engine_id: string
  model: { seed: number | string; intensity_bps: number; arrival_rate_ppm_per_second: number; competitor_lots: number | string }
  strategies: {
    id: string
    quote_unit: string
    stress_gate_passed: boolean | null
    levels: { relative_intensity: string; net_profit: string; fill_count: number | string; blocked_loss_reserve: string }[]
  }[]
}

export type SeriesQuality = { source_sha256: string } & (
  | { status: "validated"; instrument_count: number }
  | { status: "quarantined"; reason: string; instrument: string | null; row: number | null }
)

export interface LabReports {
  [path: `/run/${string}`]: RunDetail
  "/funnel": FunnelReport
  "/studies": { runs: RunSummary[]; series_quality: boolean; maker_competition: boolean }
  "/runs": { runs: RunSummary[] }
  "/ledger": { trials: LedgerEntry[]; inspections: LedgerEntry[] }
  "/compare": Comparison
  "/series-quality": SeriesQuality
  "/maker-competition": MakerReport
}

export async function readLab<P extends LabPath>(path: P, signal: AbortSignal) {
  const endpoint = isRunPath(path) ? `/runs/${path.slice("/run/".length)}` : path
  const response = await fetch(`/api/lab${endpoint}`, { signal })
  const json = response.headers.get("content-type")?.includes("application/json")
  if (!json && response.status === 404) return { data: null, mock: false, raw: "" }
  if (!json || (!response.ok && response.status !== 404)) {
    throw new Error(`Lab API returned HTTP ${response.status}.`)
  }
  const raw = await response.text()
  // Keep archived integer labels exact when they exceed JavaScript's safe range.
  const data = JSON.parse(raw, (_key, value: unknown, context?: { source?: string }) =>
    typeof value === "number" && Number.isInteger(value) && !Number.isSafeInteger(value)
      ? context?.source ?? value
      : value,
  ) as LabReports[P] & { mock?: boolean }
  const mock = data.mock === true
  return response.status === 404 ? { data: null, mock, raw: "" } : { data, mock, raw }
}
