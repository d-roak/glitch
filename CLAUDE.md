# Glitch

Quant trading monorepo — market data, execution, and risk infrastructure across CEXs, DEXs, and prediction markets.

## Project Structure

```
glitch/
├── knowledge/      Obsidian vault (learning roadmap, books, papers, concepts)
├── strategies/     Private submodule (git@github.com:d-roak/glitch-strategies.git)
├── research/       Private submodule
├── execution/      Engines, broker adapters, order types, simulators
├── risk/           Limits, monitors, reports
├── data/           Scrapers, pipelines, schemas, vendor adapters
├── visualization/  Dashboards, plots, reports
├── libs/           Shared libraries (core types, utils, math helpers, I/O)
├── infra/          Docker, CI/CD, scripts
├── docs/           Architecture decisions, runbooks, API docs
├── tests/          Integration tests (unit tests live next to source)
└── config/         Base/dev/prod config (no secrets — use env vars)
```

## Conventions

### Git

- Conventional commits: `feat:`, `fix:`, `refactor:`, `docs:`, `test:`, `chore:`
- Short descriptions, no Claude attribution
- Commits signed as the user
- Never force push to main

### Languages

- Rust is the primary language for execution, data pipelines, risk, and libs
- Python only for notebooks, exploratory analysis, and quick prototyping
- Key Rust crates: tokio, serde, reqwest, rust_decimal, ta
- Key Python libraries: numpy, pandas, scipy, statsmodels, matplotlib

### Knowledge Base

- `knowledge/` is an Obsidian vault — notes use `[[wikilinks]]` and YAML frontmatter
- Templates in `knowledge/templates/` for books, papers, concepts, courses
- Maps of Content (MOCs) in `knowledge/concepts/` organize topics
- Notes follow the structure: What It Is, Why It Matters, Key Equations, Resources, Connections
- New concept notes go in `knowledge/concepts/`, books in `books/`, papers in `papers/`

### Private Submodules

- `strategies/` and `research/` are private git submodules — never leak their contents into the main repo
- Do not reference specific strategy names, logic, signals, or research findings in public code, docs, or commit messages
- The `strategies/_template/` provides shared types (Strategy trait, Signal struct) used by concrete strategies in the submodule

### Testing

- Unit tests live next to their source (`#[cfg(test)]` modules in Rust, `test_*.py` for Python)
- Integration and cross-system tests go in `tests/`

### Secrets

- Never commit `.env`, credentials, API keys, or private keys
- Use `.env.example` as reference for required environment variables
- Secrets go in environment variables or a vault service

## Key Architectural Decisions

- **Monorepo**: everything in one repo for easy cross-referencing and shared libs
- **Component independence**: most crates should be usable standalone — e.g. `glitch-data-polymarket` should let someone fetch Polymarket data without pulling in Binance, Uniswap, or anything else. Prefer one crate per connector/component over monolithic crates with feature flags. Shared types live in `glitch-core`.
- **Obsidian for knowledge**: interconnected notes with graph view, not flat docs
- **Data pipeline**: ingestion → normalization → storage → feature computation → signal → execution

### Visualization Stack

Three tiers, each purpose-built for a different workflow:

- **Jupyter** (`research/`) — exploratory analysis, backtesting, signal research. Python notebooks with numpy/pandas/matplotlib. Output stays in research submodule.
- **Grafana** — live monitoring of production feeds. Reads from Prometheus metrics exported by `glitch-viz::metrics` (`:9000/metrics`). Dashboards for quote spreads, trade volumes, latency, system health.
- **TUI** (`visualization/tui/`) — real-time execution monitoring. Rust `ratatui` terminal UI for watching active orders, fills, P&L, heartbeat status, and position state during live trading. This is the operator console — not for research, not for historical analysis.

## Best Practices

- Write clear, concise commit messages without mentioning Claude
- Keep documentation in `knowledge/` and `docs/`, not in code comments
- Break down complex logic into small, testable functions
- Before committing, run tests and ensure no secrets are included
- Clean up code and notes regularly — remove dead code, update stale notes

## What Not to Do

- Don't add features beyond what's requested
- Don't over-abstract — three similar lines is better than a premature helper
- Don't commit large data files (parquet, csv, h5) — they're gitignored
- Don't modify `knowledge/.obsidian/workspace.json` — it's user-specific
- Don't reference strategy or research details in public code, docs, or commit messages
