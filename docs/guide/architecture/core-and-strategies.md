---
title: Rust core and Python strategies
description: Rust owns validation and paper accounting. Python provides strategy and research tools.
order: 2
---

Rust centralizes exact decimal accounting, explicit rounding, validation, and evidence storage so replay and bindings use the same rules. Python lets researchers write signals, test techniques, and work in notebooks without reimplementing fills or costs.

```text
Offline Python -> glitch-py (PyO3) ----------> Rust paper replay
Dashboard draft -> sandbox -> signal vector -> Rust paper replay
```

The PyO3 path is for trusted research code. Dashboard-authored Python goes through the [strategy sandbox](strategy-sandbox.md).

| Crates | Responsibility |
| --- | --- |
| `glitch-num`, `glitch-canon` | Exact decimals and rounding, canonical JSON and hashes |
| `glitch-data`, `glitch-collect` | Market schemas and validation, bounded public collection |
| `glitch-engine`, `glitch-polymarket` | Deterministic replay and accounting, binary contract depth and fee rules |
| `glitch-risk`, `glitch-stats` | Risk validation and research statistics |
| `glitch-store`, `glitch-lab` | Registry and artifacts, study runner and read-only viewer |
| `glitch-feeds`, `glitch-web` | Feed jobs and dashboard API, shared web serving and bind policy |
| `glitch-cli`, `glitch-py` | Operator commands and native Python bindings |
| `glitch-journal`, `glitch-exec-hl`, `glitch-exec-pm` | Intent and reconciliation records, venue-specific response parsing and replay or offline order preparation |
| `glitch-parity` | Fixture diagnostics outside the main Cargo workspace |

See the [Rust design](../../rust.md), [workspace manifest](../../../Cargo.toml), and [Python package](../../../python/pyproject.toml).
