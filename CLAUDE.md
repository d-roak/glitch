# Glitch

Quant trading platform — two surfaces, one engine:

- **Internal platform** — Rust monorepo (data, execution, risk, viz).
- **Public webapp** — TypeScript (Next.js) where users author strategies via no-code blocks or Python; both compile to the same canonical strategy graph.

Start here: [docs/README.md](docs/README.md) (vision, architecture, roadmap, conventions).

## Hard rules

- **Private submodules.** `strategies/` and `research/` are private. Never reference specific strategy names, signal logic, or research findings in public code, docs, examples, or commit messages.
- **Commits.** Conventional Commits, single-line subject, no Claude attribution / `Co-Authored-By`. Never commit unless the user explicitly says so. Never force-push to `main`.
- **Secrets.** Never commit `.env`, credentials, API keys, or private keys.

## Pointers

- Conventions (languages, git, testing, code style, what not to do): [docs/conventions.md](docs/conventions.md)
- Current state + gaps: [docs/architecture/internal-platform.md](docs/architecture/internal-platform.md)
- What to build next: [docs/roadmap.md](docs/roadmap.md)
- Session todo + lessons: `.claude/tasks/todo.md`, `.claude/tasks/lessons.md`
