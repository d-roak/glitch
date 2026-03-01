# Glitch

Quant trading monorepo — statistical arbitrage, market making, and prediction markets across CEXs, DEXs, and prediction markets.

## Project Structure

```
glitch/
├── knowledge/      Obsidian vault (learning roadmap, books, papers, concepts)
├── research/       Jupyter notebooks, experiments, findings
├── strategies/     One directory per strategy (self-contained: logic, backtest, config)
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

- Rust is the primary language for strategies, execution, data pipelines, risk, and libs
- Python only for research notebooks, exploratory analysis, and quick prototyping
- Key Rust crates: tokio, serde, reqwest, rust_decimal, ta
- Key Python libraries (research only): numpy, pandas, scipy, statsmodels, matplotlib

### Knowledge Base

- `knowledge/` is an Obsidian vault — notes use `[[wikilinks]]` and YAML frontmatter
- Templates in `knowledge/templates/` for books, papers, concepts, courses
- Maps of Content (MOCs) in `knowledge/concepts/` organize topics
- Notes follow the structure: What It Is, Why It Matters, Key Equations, Resources, Connections
- New concept notes go in `knowledge/concepts/`, books in `books/`, papers in `papers/`

### Strategies

- Each strategy is a self-contained directory under `strategies/`
- Contains: strategy logic, backtest harness, config.yaml, README with hypothesis/results
- Use `strategies/_template/` as starting point for new strategies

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
- **Strategy isolation**: each strategy is self-contained and independently deployable
- **Research → production pipeline**: `research/` for exploration, `strategies/` for validated approaches
- **Data pipeline**: ingestion → normalization → storage → feature computation → signal → execution

## Best Practices

- Write clear, concise commit messages without mentioning Claude
- Keep documentation in `knowledge/` and `docs/`, not in code comments
- Break down complex logic into small, testable functions
- Separate research code (not optimized) from production code (optimized, tested)
- Before implementing a new strategy, write a research note outlining the hypothesis and approach
- Before committing, run tests and ensure no secrets are included
- Clean up code and notes regularly — remove dead code, update stale notes, archive old strategies

## What Not to Do

- Don't add features beyond what's requested
- Don't over-abstract — three similar lines is better than a premature helper
- Don't commit large data files (parquet, csv, h5) — they're gitignored
- Don't modify `knowledge/.obsidian/workspace.json` — it's user-specific
