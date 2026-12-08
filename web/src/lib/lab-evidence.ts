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
  | { kind: "dashboard"; strategy_id: string; trial_number: number; inputs_json: string; outcome_json: string | null }
  | { kind: "imported"; archive_json: string; reports: { source: string; report: ArchiveReport }[] }
  | { kind: "native"; evidence_reason: string; created_at_ms: string; declaration_sha256: string;
      evaluator_sha256: string; cells: { id: string; coverage_href?: string | null; inputs_json: string; outcome_json: string | null; diagnostics: Diagnostics | null }[] }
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
