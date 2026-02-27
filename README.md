# Glitch

Quantitative trading, statistical arbitrage, and market making — across prediction markets, CEXs, and DEXs.

## Structure

```
glitch/
├── knowledge/          Obsidian vault — learning resources, papers, books, concept notes
├── research/           Active quantitative research (notebooks, experiments, findings)
├── strategies/         Trading strategies (one directory per strategy)
├── execution/          Order routing, broker adapters, execution engines
├── risk/               Risk control, position limits, monitoring
├── data/               Scrapers, pipelines, schemas, vendor adapters
├── visualization/      Dashboards, plots, reports
├── libs/               Shared internal libraries (core types, utils, math, I/O)
├── infra/              Docker, CI/CD, deployment scripts
├── docs/               Architecture docs, runbooks, API docs
├── tests/              Cross-cutting integration tests
└── config/             Environment and deployment configuration
```

## Knowledge Base

The `knowledge/` directory is an [Obsidian](https://obsidian.md) vault. Open it as a vault in Obsidian to navigate the interconnected notes, graph view, and Maps of Content.

Start at `knowledge/Home.md` for the complete learning roadmap.

## Getting Started

1. Clone the repo
2. Open `knowledge/` as an Obsidian vault
3. Start with [[Tier 1 — Fundamentals]] in the roadmap
