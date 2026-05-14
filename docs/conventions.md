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

## Toolchains

Every toolchain has a single source of truth checked into the repo root. Local dev, CI, and Docker builds all read from it — never duplicate the version in multiple places.

- **Rust**: `rust-toolchain.toml` (`channel = "1.93"`). `rustup` honors it automatically. The Docker base image (`rust:X-bookworm`) is just a bootstrap and must be ≥ the pinned channel.
- **Node + pnpm**: root `package.json` `packageManager` field (`pnpm@10.12.3`). `corepack` honors it automatically. Docker `node:X-alpine` base must be ≥ the Node version that pnpm version requires.
- **Third-party CLI tools** installed in Docker (`cargo install`, `npm install -g`, etc.): always pin with `--version` / `--locked`. Unpinned `cargo install <tool>` re-resolves to whatever's latest at build time and silently breaks when transitive deps bump their MSRV.

When a toolchain version bumps, update the source-of-truth file; the Dockerfile base image only needs to change if the new version exceeds it.

## Fixes

- **Always do the durable fix, never the local workaround.** If a build is breaking because a tool is unpinned, pin it at the source — don't just bump the Dockerfile. If a test is flaky because of a race, fix the race — don't add a retry. If a dep is broken on one machine, find the version skew — don't add a per-machine override.
- Fix the root cause, not the symptom. The symptom recurring elsewhere is a sign you patched the wrong layer.
- If you're tempted to leave a `TODO`, a `// HACK`, or "we should clean this up later" — stop and do it now or explicitly file it. Later never comes.

## What not to do

- Don't add features beyond what's requested.
- Don't over-abstract — three similar lines is better than a premature helper.
- Don't commit large data files (parquet, csv, h5) — they're gitignored.
- Don't modify `knowledge/.obsidian/workspace.json`.
- Don't reference strategy or research details in public code, docs, or commit messages.
- Don't skip pre-commit hooks (`--no-verify`) without explicit user permission.
