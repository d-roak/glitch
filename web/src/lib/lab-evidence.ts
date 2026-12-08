import type { RunSummary } from "./lab-api"

export interface Series {
  title: string
  low: string
  high: string
  points: { time_ms: string; value: string; marker: "entry" | "exit" | null }[]
}

export interface Decision {
  time_ms: number | string
  token: string
  stage: "analysed" | "filtered" | "passed" | "executed"
  reason: string | null
}

export interface Diagnostics {
  charts: Series[]
  token_prices: Series[]
  decisions: Decision[]
  histograms: { title: string; bins: [string, number][] }[]
  baseline: { metric: string; strategy: string; baseline: string } | null
}

type CaseRows = [string, string, string][]

export type ArchiveReport =
  | { kind: "unavailable"; message: string }
  | { kind: "paper"; diagnostics: Diagnostics }
  | { kind: "cases"; groups: { market: string | null; status: string | null; rows: CaseRows }[] }
  | { kind: "scenarios"; notes: string; rows: CaseRows }
  | { kind: "synthetic"; rows: [string, number, number][] }

export type RunDetail = { summary: RunSummary; live_eligible: false } & (
  | { kind: "imported"; archive_json: string; reports: { source: string; report: ArchiveReport }[] }
  | { kind: "native"; evidence_reason: string; created_at_ms: string; declaration_sha256: string;
      evaluator_sha256: string; cells: { id: string; inputs_json: string; outcome_json: string | null; diagnostics: Diagnostics | null }[] }
)

export interface Gate {
  status?: string
  reason?: string
  threshold?: { excess_net_gt?: string }
  value?: {
    best_rule?: string
    excess_net?: string
    candidate_net?: string
    candidate_net_by_window?: string[]
    rules?: { rule: string; net: string; net_by_window: string[] }[]
  }
  shifted_gates?: Record<string, Gate>
}

export interface FunnelIdea {
  idea: { id: string; hypothesis: string; rationale: string; failure_mode: string; proposer_model?: string; knowledge_cutoff?: number | string }
  declaration_sha256: string
  inputs_json: string
  written_n: number
  started_n: number | null
  status: string
  verdict: { gates?: Record<string, Gate> } | null
}

export interface FunnelReport {
  runs: { run: string; stages: { label: string; count: number; percent: string }[]; ideas: FunnelIdea[] }[]
  gate_labels: [string, string][]
}

const exampleSeries = (title: string, values: string[]): Series => ({
  title, low: values[2], high: values[1],
  points: values.map((value, index) => ({
    time_ms: String(1780000000000 + index * 60000), value,
    marker: index === 0 ? "entry" : index === 2 ? "exit" : null,
  })),
})

export const demoNativeRun: RunDetail = {
  kind: "native", summary: { id: "2", study: null, evidence: "EXPLORATORY", recorded_trials: 1, declared_cells: 1, inherited_trials: "unknown" },
  live_eligible: false, evidence_reason: "Synthetic example of an exploratory run.",
  created_at_ms: "1780000000000", declaration_sha256: "Unavailable for demo data", evaluator_sha256: "Unavailable for demo data",
  cells: [{
    id: "Example paper cell", inputs_json: '{"example": true}', outcome_json: '{"status": "completed", "example": true}',
    diagnostics: {
      charts: [exampleSeries("Equity (USDC)", ["100", "120", "90"]), exampleSeries("Drawdown (%)", ["0", "0", "-25.00"])],
      decisions: [
        { time_ms: 1780000000000, token: "Example token", stage: "executed", reason: null },
        { time_ms: 1780000060000, token: "Example token", stage: "filtered", reason: "Insufficient depth" },
      ],
      histograms: [{ title: "Rejection reasons", bins: [["Insufficient depth", 1]] }],
      token_prices: [], baseline: null,
    },
  }],
}

export const demoFunnel: FunnelReport = {
  gate_labels: [["costs", "2× costs"], ["look_ahead", "One-bar delay"]],
  runs: [{
    run: "Example research journal",
    stages: [
      { label: "Hypotheses written", count: 1, percent: "100.00" },
      { label: "Coded and backtested", count: 1, percent: "100.00" },
      { label: "Profitable after 2× costs", count: 0, percent: "0.00" },
      { label: "Unseen data gate (Sharpe ≥ 0.5)", count: 0, percent: "0.00" },
      { label: "Profitable in 5 of 6 windows", count: 0, percent: "0.00" },
      { label: "t > 3 and DSR ≥ 0.95", count: 0, percent: "0.00" },
    ],
    ideas: [{
      idea: { id: "Example depth filter", hypothesis: "Require deeper books before a paper entry.", rationale: "Thin books can amplify slippage.", failure_mode: "The edge disappears after fees." },
      declaration_sha256: "Unavailable for demo data", inputs_json: '{"example": true}', written_n: 0, started_n: 1,
      status: "Rejected", verdict: { gates: { costs: { status: "FAIL", reason: "Net expectancy failed at 2× costs." } } },
    }],
  }],
}
