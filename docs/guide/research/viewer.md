---
title: Reading Lab evidence
description: Trace a study through its run details, inspection history and hypothesis funnel.
order: 5
---

The dashboard opens on a static landing page at `/`. Select **Dashboard** to open Strategies, or use a direct link such as `/data/feeds` or `/markets`.

The dashboard is a workspace: each page opens in a window you can move, resize, minimize, maximize and close. The dock at the bottom opens apps; selecting an app that is already open brings its frontmost window forward, and Shift-select opens another window. Ctrl/⌘ K opens a palette: type to open a page, a path such as `/markets/ETH-USDC`, a strategy or its editor, or to switch to an open window. Opening a page that is already open focuses its window; any other page gets a new window, so two markets can sit side by side. Each window keeps its own Back history. The address bar follows the focused window, so a copied link reopens that page. When the browser window changes size, windows scale with it and stay on screen. The layout is saved in the browser and restored on the next visit. On screens narrower than 768 px, the focused window fills the screen. The glitch link in the dock returns to the landing page.

**Markets** opens a pair with up to six venues selected. The **Venues** buttons pick which venues every panel shows: one venue adds its stats and a candle chart, two to twelve compare them. The selection is part of the link, as `/markets/BTC-USD/coinbase` for one venue or `/markets/BTC-USD?venues=binance,coinbase` for several. An unknown or repeated venue in the link shows an error that lists the available venues.

| Panel | One venue | Several venues |
| --- | --- | --- |
| Price | Candles with interval and SMA | Close price per venue on one chart |
| Order books | Book levels, or a quote ladder for a pool | One book or ladder per venue, side by side |
| Bid / ask quotes | Quotes over time and spread versus the reference | Same, ranked by spread |
| Bid / ask depth | Cumulative depth versus the reference mid | Same, one line per venue |
| Trades | Executed orders the venue reports | All venues in one tape, newest first |

Pools report quotes, not candles, so their price panel points to the quotes and depth.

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
