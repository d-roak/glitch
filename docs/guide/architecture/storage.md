---
title: Storage and evidence
description: See where market history, trial records, and operational state live and which records are append-only.
order: 4
---

```text
feeds-data
  archive files + coverage ledgers -> replay inputs
  jobs.sqlite3                     -> editable drafts, job state, results
  registry.sqlite3                 -> append-only evidence -> export -> lab-data (read-only)

Separate venue journal            -> intents, order state events, halt events
```

| Store | Write rules |
| --- | --- |
| Market archive | Rules depend on the format. Keep immutable captures and rejected inputs with their original hashes. Coverage ledgers record collected windows. See [market data](../../data-feeds.md), [tick captures](../../ticks.md), and [archive validation](../../archived-series.md). |
| Research registry | SQLite evidence tables reject updates, deletes, and replacement. A trial reservation and its outcome are separate records. Artifacts are addressed by content hash. Mock feeds use `mock-research.sqlite3`. |
| Feeds jobs database | Job state and drafts change over time. Run note corrections add a note while retaining earlier notes. |
| Order journal | The separate SQLite journal binds to one venue, network and account. It persists intent before a send permit and records transitions as new events. Paper dashboard jobs use their own database. |

Lab reads a settled registry snapshot and its artifact files. Restarting Lab with a new snapshot refreshes the viewer. See [snapshot export](../../dashboard-research-evidence.md), [registry storage](../../../crates/glitch-store/README.md), and the [journal design](../../hardening-journal-proof.md).
