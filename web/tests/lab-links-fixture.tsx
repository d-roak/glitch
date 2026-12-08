import { renderToStaticMarkup } from "react-dom/server"
import { RunPage } from "../src/evidence-pages"
import { Studies } from "../src/lab-page"
import type { RunDetail } from "../src/lib/lab-evidence"

export function renderLabRunLinks() {
  const run: RunDetail = {
    kind: "native",
    summary: { id: "42", study: null, evidence: "EXPLORATORY", recorded_trials: 0, declared_cells: 1, inherited_trials: "unknown" },
    evidence_reason: "Fixture",
    live_eligible: false,
    created_at_ms: "1",
    declaration_sha256: "declaration",
    evaluator_sha256: "evaluator",
    cells: [{ id: "fixture", coverage_href: "/api/lab/coverage#fixture", inputs_json: "{}", outcome_json: null, diagnostics: null }],
  }
  return renderToStaticMarkup(<><Studies runs={[]} maker={false} /><RunPage run={run} /></>)
}
