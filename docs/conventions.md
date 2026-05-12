# Conventions

Workflow, code, and operational rules for the repo. CLAUDE.md points here; this is the source of truth.

## Languages

- **Rust** is primary: execution, data pipelines, risk, libs, API.
- **Python** is for notebooks, exploratory analysis, and prototyping (under `research/`).
- **TypeScript** is the webapp only (`webapp/`).

Key Rust crates: `tokio`, `serde`, `reqwest`, `rust_decimal`, `ta`, `axum`, `utoipa`.
Key Python libs: `numpy`, `pandas`, `scipy`, `statsmodels`, `matplotlib`.
Webapp stack: Next.js (App Router) + React 19 + Tailwind v4 + Phosphor icons.

## Git

- Conventional Commits: `type(scope): description` — `feat`, `fix`, `chore`, `refactor`, `docs`, `test`, `ci`, `style`, `perf`, `build`.
- One-line subjects. No body unless explicitly asked.
- No Claude attribution, no `Co-Authored-By`. Commits are authored by the user.
- Never force-push to `main`.
- Never commit automatically — only when the user explicitly asks ("commit", "commit the changes").

## Testing

- Unit tests next to source (`#[cfg(test)]` in Rust, `test_*.py` for Python).
- Cross-system integration tests in `tests/` — Python pipeline lives under `tests/integration/`, runs via `pytest` (config in `pytest.ini`). Network-free; fixtures in `tests/fixtures/`.
- Pre-merge: `just ci` green (fmt-check + clippy `-D warnings` + Rust tests) and `pytest tests/integration/` green.
- CI: `.github/workflows/ci.yml` runs the same on PR.

## Secrets

- Never commit `.env`, credentials, API keys, or private keys.
- `.env.example` enumerates required env vars.
- Production reads from environment variables or a vault.

## Private submodules

- `strategies/` and `research/` are private git submodules.
- **Never** reference specific strategy names, signal logic, or research findings in public code, docs, examples, or commit messages.
- `strategies/_template/` provides shared types (`Strategy`, `OrderStrategy`, `Signal`); concrete strategies live in the submodule.

## Knowledge base

- `knowledge/` is an [Obsidian](https://obsidian.md) vault.
- Notes use `[[wikilinks]]` and YAML frontmatter.
- Templates in `knowledge/templates/` for books, papers, concepts, courses.
- Maps of Content (MOCs) under `knowledge/concepts/`.
- New concept notes go in `knowledge/concepts/`; books in `books/`; papers in `papers/`.
- Note structure: What It Is, Why It Matters, Key Equations, Resources, Connections.
- **Never** modify `knowledge/.obsidian/workspace.json` — user-specific.

## Webapp

- Source in `webapp/` (pnpm workspace). The Rust workspace is unchanged.
- Icons: always [Phosphor Icons](https://phosphoricons.com/) (`@phosphor-icons/react`). Never Lucide, Heroicons, etc.
- Typed API client is generated from `docs/api/openapi.yaml` — regenerate with `just webapp-gen-api` after API changes.

## Code style

- Small, testable functions. Three similar lines beats a premature helper.
- Don't add features, error handling, or abstractions beyond the task.
- Default to no comments. Only comment on non-obvious WHY (hidden constraint, workaround, surprising behavior).
- Documentation lives in `knowledge/` and `docs/`, not in code comments.

## What not to do

- Don't add features beyond what's requested.
- Don't over-abstract — three similar lines is better than a premature helper.
- Don't commit large data files (parquet, csv, h5) — they're gitignored.
- Don't modify `knowledge/.obsidian/workspace.json`.
- Don't reference strategy or research details in public code, docs, or commit messages.
- Don't skip pre-commit hooks (`--no-verify`) without explicit user permission.
