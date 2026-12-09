---
title: Evidence statuses
description: Read report badges and gate verdicts at the level their evidence supports.
order: 60
---

# Evidence statuses

| [Status](../glossary.md) | What you can say |
| --- | --- |
| `SYNTHETIC` | Synthetic inputs exercise the workflow or accounting. |
| `EXPLORATORY` | The run describes an evaluated sample or motivates a hypothesis. |
| `PROSPECTIVE` | Verified collection and evaluated receipts follow the frozen declaration, with matching run code. |
| `STALE` | The current code differs from the run's source manifest. Cite the result against its original code. |
| `CONTAMINATED` | The gate found a compromised evaluation window. Treat the result as exploratory. |

A paper gate verdict of `PASS` means the frozen run met its required checks.
`FAIL` means the required checks were not all satisfied. Live eligibility
remains `false`.

**Worked example (illustrative).** A prospective run with 89 observation days
and 30 fully accounted closed trades is labeled insufficient by the report
classifier. The minimums are 90 days and 30 closed trades. The run can establish
when its evidence was collected. The classifier makes no consistent-return claim.

See the [report classifier](../../../crates/glitch-lab/src/evidence/classification.rs)
and [gate rules](../../research-loop.md#journal-freeze-and-gate).
