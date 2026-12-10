---
title: Repository map
description: Find the code, tests, and evidence for each part of glitch.
order: 2
---

# Repository map

- `crates/glitch-web`: shared local and tailnet bind policy and dashboard bundle serving.
- `crates/glitch-num/`: exact decimals, explicit rounding, and integer ticks and lots.
- `crates/glitch-canon/`: strict canonical JSON, SHA-256, and provenance manifests.
- `crates/glitch-chain/`: offline EVM profile validation, block-window selection, and rule hashes.
- `crates/glitch-mev/`: offline candidate gas pricing, trace calibration, and shadow gas accounting.
- `crates/glitch-risk/`: account and order validation, exposure, and binary risk limits.
- `crates/glitch-data/`: market data types and validation, including public tick archives.
- `crates/glitch-feeds/`: local archive coverage and paper-research sync jobs.
- `crates/glitch-polymarket/`: binary contracts, depth, fees, and paper accounting.
- `crates/glitch-engine/`: deterministic carry, daily reversal, forward replay, and inventory accounting.
- `crates/glitch-stats/`: trade statistics and research diagnostics.
- `crates/glitch-store/`: append-only SQLite registry and content-addressed artifacts.
- `crates/glitch-lab/`: study declarations, runner, evidence ledgers, reports, and read-only viewer.
- `crates/glitch-collect/`: bounded public market, tick, and account reads.
- `crates/glitch-host/`: authenticated, read-only container inventory and redacted container log API. See [the admin container service](../../container-dashboard.md).
- `crates/glitch-journal/`: durable order intents, send permits, and reconciliation.
- `crates/glitch-exec-hl/`: reserved for the Hyperliquid execution boundary.
- `crates/glitch-exec-pm/`: reserved for the Polymarket execution boundary.
- `crates/glitch-cli/`: reserved for shared operator command wiring.
- `crates/glitch-py/`: PyO3 bindings for the Python research layer.
- `crates/glitch-parity/`: standalone fixture diagnostics outside the main Cargo workspace.
- `python/`: strategy techniques, research API, and lab launcher.
- `provenance/`: historical Python source manifests. See [the Python archive](../../python-archive.md).
- `golden/`: committed fixtures and their append-only manifest.
- `docs/solana-memecoin.md`: glitch-native Solana memecoin paper pipeline, data limits, and study evidence.
- `docs/`: architecture, research assumptions, data contracts, and operating procedures.

- Dashboard routes, pages, API clients and UI tests live in [glitch-web](https://github.com/glitch-trading/glitch-web), cloned next to this repository as ../glitch-web. Chart components live in the glitch-charting repository.
- `deploy/` and `.github/workflows/`: container checks and CI.

Start with the [contributor guide](index.md). Keep [research records](../../README.md)
and the [golden archive](../../golden-fixtures.md) append-only.
