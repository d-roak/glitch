# Glitch Docs

Source-of-truth documents for the platform. Implementation should match these; if it diverges, update the doc in the same change.

## Start here

- [vision.md](vision.md) — mission, two product surfaces (internal platform + public webapp), principles.
- [roadmap.md](roadmap.md) — phased implementation plan with per-phase sub-agent prompts.
- [conventions.md](conventions.md) — workflow, code, and operational rules (git, languages, secrets, submodules, what not to do).

## Architecture

- [architecture/overview.md](architecture/overview.md) — system diagram, layers, surfaces, process topology.
- [architecture/strategy-graph.md](architecture/strategy-graph.md) — canonical strategy graph shared by no-code and Python.
- [architecture/aggregators.md](architecture/aggregators.md) — venue normalization and order routing.
- [architecture/webapp.md](architecture/webapp.md) — public TypeScript webapp.
- [architecture/internal-platform.md](architecture/internal-platform.md) — current Rust stack and gaps.

## Component docs

- [data/](data/) — connector design notes, schemas.
- [execution/](execution/) — broker adapters, order semantics, simulators.
- [visualization/](visualization/) — TUI, Grafana, JSONL/Prometheus.
- [api/](api/) — generated OpenAPI for `glitch-api` (emitted at build, see Phase 4 in the roadmap).
- [runbooks/](runbooks/) — operational procedures. Highlights: [risk-circuit-breaker.md](runbooks/risk-circuit-breaker.md), [just.md](runbooks/just.md).
- [security/audit-order-execution.md](security/audit-order-execution.md) — order-execution security audit notes.
- [grafana-polymarket-cron.md](grafana-polymarket-cron.md) — Grafana dashboard for the Polymarket accumulate cron.

## Conventions

- Public docs and public code never reference `strategies/` or `research/` submodule internals.
- Diagrams are ASCII so they render in plain Markdown and diff cleanly.
- Cross-link with relative paths.
