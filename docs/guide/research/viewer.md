---
title: Reading Lab evidence
description: Trace a study through its run details, inspection history and hypothesis funnel.
order: 5
---

The dashboard opens on a static research landing page at `/`. Select **Dashboard** to open Strategies, or use a direct link such as `/data/feeds` or `/markets`. The Glitch link in the sidebar returns to the landing page.

The [read-only viewer](../../lab/paper-viewer.md) reads a snapshot taken at startup. Refresh the snapshot and restart the viewer to see later records.

| Page | What to check |
| --- | --- |
| Studies | Registry studies by run ID and imported snapshots grouped by study ID. Check the evidence badge, then open a run. |
| Runs | Recorded cells versus declared cells and inherited trials. Imported runs point to their archived ledger. Open a row for outcomes, provenance and any available diagnostics. Dashboard backtests appear here once recorded in the snapshot. |
| Ledger | Trial entries show what was recorded. Inspection entries show what windows were accessed and why. A declaration-filtered ledger can still show registry-wide inspections. |
| Funnel | Expand an idea to see its rationale, failure mode, declaration hash, trial counts and rejection reasons. The bars are cumulative across stages and use a logarithmic scale. The last bar requires the full passing verdict. Pending ideas have no verdict yet. Started ideas with a missing verdict still count as attempts. |

Native run details in the dashboard link gate results and trial entries by declaration hash. Use the hash to connect a result to its frozen inputs. Missing or corrupt archived artifacts appear as unavailable. Where a chart is present, read its recorded inputs and units before interpreting it.

| Status | Meaning |
| --- | --- |
| `EXPLORATORY` | Reused history, an explicitly exploratory declaration or insufficient proof of fresh data. |
| `PROSPECTIVE` | Provenance establishes post-declaration collection and receipt under the frozen rules. The classifier flags insufficient coverage below 90 days or 30 fully accounted closes. The current viewer uses unverified provenance for its run badges, so a sealed inspection entry by itself does not award this badge. |
| `SYNTHETIC`, `MOCK DATA`, `HYPOTHETICAL` | Fixture inputs, a marked mock snapshot, or simulated assumptions such as maker competition. These show accounting, diagnostics or modeled scenarios. |
| `STALE` | The current code differs from recorded code. Keep the original result and its hashes. Use frozen source for replay or a fresh declaration for a new study. |
| `CONTAMINATED` | An evaluation window begins before the frozen proposer cutoff. Treat the verdict as exploratory. |

Try the funnel export offline from the repository root with a synthetic registry.

```sh
mock_dir=$(mktemp -d)
cargo run --locked --offline -p glitch-lab -- seed-mock "$mock_dir"
cargo run --locked --offline -p glitch-lab -- ideas funnel "$mock_dir/registry.sqlite3" > "$mock_dir/funnel.html"
```

Open the file at `$mock_dir/funnel.html`. The mock idea records two round trips against a minimum of 100, a cost rejection and a synthetic holdout. This is a seeded verdict for reading the report. Research and paper records keep live eligibility false.
