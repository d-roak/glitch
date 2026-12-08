import { demoFunnel, demoNativeRun, type FunnelReport, type RunDetail } from "./lab-evidence.ts"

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
  evidence: string
  recorded_trials: number | null
  declared_cells: number | null
  inherited_trials: string
}

export interface LedgerEntry {
  id: string
  created_at_ms: string
  payload_json: string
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

const exampleRuns: RunSummary[] = [
  { id: "1", study: "Example archived study", evidence: "STALE", recorded_trials: null, declared_cells: null, inherited_trials: "unknown" },
  { id: "2", study: null, evidence: "EXPLORATORY", recorded_trials: 1, declared_cells: 1, inherited_trials: "unknown" },
]

const demo: Partial<LabReports> = {
  "/funnel": demoFunnel,
  "/run/2": demoNativeRun,
  "/studies": { runs: exampleRuns, series_quality: false, maker_competition: false },
  "/runs": { runs: [...exampleRuns].reverse() },
  "/ledger": { trials: [{ id: "1", created_at_ms: "1780000000000", payload_json: '{"example":true,"status":"unavailable"}' }], inspections: [] },
}

export async function readLab<P extends LabPath>(path: P, signal: AbortSignal) {
  const endpoint = isRunPath(path) ? `/runs/${path.slice("/run/".length)}` : path
  const response = await fetch(`/api/lab${endpoint}`, { signal })
  const json = response.headers.get("content-type")?.includes("application/json")
  if (!json && (response.ok || response.status === 404)) {
    const data = demo[path] ?? null
    return { data, demo: data !== null, mock: false, raw: JSON.stringify(data, null, 2) }
  }
  if (response.status === 404 && json) return { data: null, demo: false, mock: false, raw: "" }
  if (!response.ok || !json) throw new Error(`Lab API returned HTTP ${response.status}.`)
  const raw = await response.text()
  // Keep archived integer labels exact when they exceed JavaScript's safe range.
  const data = JSON.parse(raw, (_key, value: unknown, context?: { source?: string }) =>
    typeof value === "number" && Number.isInteger(value) && !Number.isSafeInteger(value)
      ? context?.source ?? value
      : value,
  ) as LabReports[P] & { mock?: boolean }
  return { data, demo: false, mock: data.mock === true, raw }
}
