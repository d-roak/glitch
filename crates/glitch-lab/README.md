# Lab dataset manifests

Deserialize a JSON `DatasetRecord`, then pass it and two local file paths to
`DatasetCatalog::register`. A record contains the dataset ID, the lowercase
SHA-256 digests of the dataset and its provenance, and a half-open coverage
window in Unix milliseconds. The caller declares coverage. The catalog checks
the bytes and window shape and has no downloader or venue-specific parser.

Hash the source files as-is, including whitespace and trailing newlines in
`docs/experiments/*-provenance.json`. Paths are local inputs and do not enter
the manifest. Registered IDs cannot be replaced within a catalog. Call
`verify` to check the files again at use time if they may have changed.

Select registered IDs with `snapshot`. Version 1 hashes the UTF-8 bytes of
compact JSON with lexically sorted keys and records ordered by dataset ID.
The manifest binds the exact declared metadata and hashes. The caller must
retain the manifest and source bytes for replay since the current catalog
lives in memory. A snapshot provides no evidence of prospective collection,
an untouched holdout, or eligibility for live execution.

## Durable local catalog

Use `catalog::Catalog::register` with the study registry, dataset kind, dataset
path, provenance path and declared half-open coverage window. The catalog
hashes both files as supplied and writes metadata to the append-only datasets
table. IDs are derived from the full dataset SHA-256. A repeated registration
returns the original row, including its coverage and absolute path hints, even
if the caller supplies a different copy. Keep the original paths available for
verification.

Reopen the registry to query `Catalog::coverage` or call `verified_snapshot`
before a run to recheck both files and get the version 1 snapshot digest.
Registration accepts opaque files. Its coverage is caller-declared, gap
evidence is unavailable, and all records are conservatively marked as
previously inspected. Format validation and gap extraction belong to format
adapters. The sequential study runner still accepts its existing in-memory
catalog and verifies the exact bytes passed to each evaluator.

## Installed registry commands

```sh
glitch-lab init --home reports/lab
glitch-lab declare study.toml --home reports/lab --json
glitch-lab plan my-study --home reports/lab --json
glitch-lab ledger my-study --home reports/lab --export ledger.json
glitch-lab verify --home reports/lab --json
```

The default home is `reports/lab`. Use a settled registry for inspection and
stop writers before running `plan`, `ledger`, or `verify`. A declaration
publishes the canonical study and its trial count before any execution.
Planning reads the frozen declaration by study ID. The ledger includes every
declared cell in order, including pending cells, and its optional JSON export
requires a new path. Verification checks the registry schema and payload
digests, plus the content and identity of published declaration artifacts.

## Rust source manifests

Call `code_manifest::collect_rust` at a Git workspace root with the names of the
local packages used by a run. It resolves Cargo's locked, offline all-features
graph, including build and dev dependencies across targets. The manifest hashes
tracked Rust files and package manifests in that graph, plus the workspace
manifest, Cargo lockfile and tracked Rust toolchain pin. It records the active
compiler version separately. Files are read as raw bytes. Symlinks, external
path dependencies and files larger than 16 MiB fail collection.

Run collection against a stable checkout. Relevant staged, unstaged and
non-ignored untracked changes mark the manifest dirty. Untracked files are not
included in the file map. Generated files and other non-Rust build inputs are
outside this collector's coverage. Use `digest` for the combined versioned digest
and `staleness` to compare two manifests and list added, removed and changed paths.
Metadata-only changes also produce a stale result.

This API collects the Rust portion on demand. Study declaration and execution
still use a caller-supplied digest. Build-time embedding, combining the Python
technique closure and publishing frozen source artifacts remain separate work.

## Sequential study runner

Call `declare_study` to append an ordered list of explicitly enumerated cells and
obtain a registry run ID. Each cell binds one dataset record and an evaluator-owned
configuration. Include every planned case and its full configuration in the
list. Supply a SHA-256 identity for the evaluator and its dependencies on both
declaration and execution. Callers must compute this identity from the actual
implementation. The runner compares digests and cannot inspect a Rust closure.

Call `run_study` with that ID, the local catalog and paths for each dataset and
its provenance. The evaluator receives the exact verified dataset bytes and a
deterministic seed digest. Before evaluating any cell, the runner compares the
registered records with the declaration and verifies bound content and provenance
hashes. Drift detected in this preflight returns `StudyError::DatasetChanged`
without appending outcomes. Missing files still produce unavailable outcomes.
The runner rechecks inputs when it binds each cell. Keep evaluation offline and
free of side effects.
The runner stores completed, unavailable and untestable outcomes in declaration
order. It uses the declaration timestamp for those logical records. After
interruption, use the same registry and inputs. Committed outcomes are terminal,
including unavailable ones. A conflicting append stops the runner so it can
reload the checkpoint on retry.

This API supports one dataset per cell. The evaluator boundary does not yet
implement engine or technique selection, splitters, sealed or prospective access,
or process workers. The fixture proves durable resume and deterministic registry
rows. It makes no claim about model performance or trading eligibility.

## Compare archived results and render tear sheets

Install the workspace package with `uv sync --locked`. The console takes
local UTF-8 JSON and writes to stdout. For example, a comparison input can
contain:

```json
{
  "study": "Example archived study",
  "metric": "Net return (%)",
  "sample_unit": "completed round trips",
  "rows": [
    {"id": "candidate", "n": 30, "score": "-1.08", "note": "Rejected by cost gate"},
    {"id": "baseline", "n": 24, "score": "-2.5"},
    {"id": "ablation", "n": 0, "score": null, "note": "Missing evaluation data"}
  ]
}
```

```sh
uv run glitch-lab compare comparison.json --json
uv run glitch-lab report comparison.json > report.html
uv run glitch-lab report comparison.json --format markdown > report.md
```

Use one metric, sample unit and comparable evaluation window per file. Supply
every trial, including failed or unavailable results. Preserve original gate
decisions in row notes and retain the original study artifacts for provenance.
The reporter checks the shape of the supplied rows. The caller is responsible
for study completeness, metric comparability, and the reported costs and counts.

Every row needs an explicit integer N. A finite decimal score requires positive
N. An unavailable score needs an explanatory note. Higher values rank first
using exact decimal comparison. Ties and unavailable results sort by ID, with
unavailable results last. Every report marks the selection adjustment
`unadjusted` and live eligibility false. JSON output from `report` wraps the
rendered text in a `content` field with its `format`. Reports contain no
generation time or input path.

### Export a native runner record

```sh
glitch-lab report 42 --registry snapshot.sqlite3 --html run-42.html --md run-42.md
```

Use a settled copy of the registry. The numeric ID selects a native runner
record, and the report validates its declaration and outcome checkpoints.
Pass `--code-sha256` with the current evaluator digest to compare it to the
recorded digest. A missing or different digest shows STALE. Runner v1 only
records the digest, so individual changed paths are unavailable.

Each format preserves declared cells, recorded outcomes, pending cells,
reasons and dataset coverage metadata. Failed attempts and inherited counts
are unknown from the final outcomes. Reported versioned engine metrics are
descriptive. Raw evaluator config and arbitrary metric extensions are omitted.
These exports do not rank cells or establish live eligibility.

With neither output option, the command creates
`reports/lab/tearsheets/<id>.html`. Use `--out` as an alias for `--html`,
including for an existing local `.feedback/` directory, which Git ignores.
Explicit output paths need existing parent directories. The command refuses to
overwrite files and caps each output at 2 MiB. The native binary and the Python
console use the same Rust implementation. Comparison-file reports still use
the stdout interface above.

## Archive legacy studies

```sh
cargo run --locked -p glitch-lab -- import-legacy . /path/to/lab-registry
```

The importer scans `docs/experiments/` and the immediate child study
directories of `reports/`. Committed declarations, provenance, results,
ledgers and study notes are grouped by stem. Local study outputs are grouped
by directory name and include named declarations, provenance, collections,
data hash records, summaries, results, trial reports and ledgers. Raw
datasets, capture streams and nested inputs are outside this archive.

The destination receives `registry.sqlite` and an `artifacts/` content
store. Each run links to the original files and freeze manifest by SHA-256.
Markdown indexes contain heading text and one-based table line locations.
The command emits deterministic JSON for a fixed input and registry. A
changed artifact set is a new immutable run. Committed provenance and
declaration files have a pinned byte baseline. Local provenance is checked
against the first bytes archived at that relative path, so edits before the
first import can only be detected when the recorded source digests disagree
with the freeze. A malformed provenance file, an absent code map, a digest
disagreement, or a changed provenance baseline yields `mismatch`.

All imported runs have `STALE` and `live_eligible: false`, even when the
recorded source digests match the freeze. `replay` identifies the study for
the future replay command in #194. Import reads the archive and writes the
registry without running any study.

## Browse a settled registry snapshot

```sh
uv run glitch-lab serve snapshot.db --code-sha256 HASH --comparison comparison.json
```

Open the numeric URL printed on startup. The default is
`http://127.0.0.1:8080/`. To use an address assigned by Tailscale, pass its
numeric IPv4 or IPv6 socket address with `--bind`. The process accepts only
loopback and the Tailscale address ranges. Use only a tailnet address you
control. Access is unauthenticated and any peer that can reach the listener
can read the snapshot.

The native binary also supports `cargo run -p glitch-lab -- serve snapshot.db`.
Imported legacy runs retain STALE and show their archived artifact and ledger
references.

Pass `--web-dir ../glitch-web/dist` to serve the built dashboard at `/` alongside
the archived pages at `/studies/`. The server loads the bundle at startup,
so restart it after rebuilding. Old study URLs redirect when the dashboard
is enabled. Follow [the UI build instructions](../../docs/ui.md) to create the
bundle. The lab viewer currently returns 404 for the feeds API. The dashboard
then shows the bundled demo with an explicit banner.

Use a settled copy of the lab registry. The viewer opens it read-only,
renders the pages at startup and closes SQLite before serving. Restart to
load a newer copy. Run pages show each declared cell, its committed outcome
or pending state, the trial count and the stored evaluator digest. Supply the
current evaluator digest to distinguish exploratory runs from stale runs.
A missing digest produces STALE. Inherited trials are unknown in runner v1.
Inspection events are visible in the ledger. Runner v1 has no link to a
specific recorded holdout read, so the viewer cannot establish PROSPECTIVE
for those runs. All pages report or preserve live eligibility as false.

The optional comparison input uses the same validated format and HTML renderer
as `glitch-lab report`. Omit it when there is no comparable archive. A runner
metric alone supplies neither a sample unit nor a verified comparable scope.

### D11 · Local viewer transport

Use a synchronous Rust listener over `std::net` without a new dependency.
A single connection serves one GET. The listener bounds header reads and
validates the Host against the bound address to reduce DNS rebinding exposure.
Request paths select only pre-rendered pages, and the renderer escapes registry
text. The transport opens only a listening socket. An HTTP crate would supply
a broader protocol implementation, while this local viewer needs fixed routes
and no request bodies.

## Paper validation gates

`glitch-lab gate freeze study.toml registry.sqlite3 artifacts/` stores the
canonical declaration in an existing artifact directory and seals the declared
holdout window. The trusted owner integration calls
`InspectionLedger::unseal` for `gate::holdout_window(&study)`. Use the same
registry throughout the research program and a stable source identity across
snapshots. The runner appends the holdout read before opening its archive.
A consumed window, including one read by a run that subsequently fails,
cannot serve as unseen evidence again.

```sh
glitch-lab gate study.toml registry.sqlite3 artifacts/ development.json holdout.json
```

The command prints a verdict after appending it to `ledger_entries`.
Verdicts of `FAIL` and `CONTAMINATED` are successfully recorded runs. Invocation, declaration
and persistence errors use a nonzero exit status. Missing, mismatched and
malformed archives produce failed verdicts. The verdict commits to the two
expected archive digests and the exact frozen declaration. Each reservation counts one candidate and seven baseline rules before reading
either archive. Rejected, unavailable and interrupted attempts remain in the
trial count. Previously recorded trial cells and legacy gate attempts also count.
The shifted replay is a predeclared control within the same attempt.

Add the following to a single-cell, `label_intervals` study declaration.
Replace the example metadata and hashes with the committed archive identities.

```toml
[thresholds]
signal_shift_bars = "1"
round_trips = "100"
cost_multiplier = "2"
holdout_percent = "30"
holdout_sharpe = "0.5"
walk_forward_windows = "6"
profitable_windows = "5"
t_statistic = "3.0"
deflated_sharpe = "0.95"

[validation]
groups = 7
test_groups = 1
initial_train_groups = 1
embargo_ms = 180000
max_label_horizon_ms = 180000

[gate]
baseline_ladder = ["always_long", "sma_2_8", "sma_4_16", "momentum_4", "mean_reversion_8", "breakout_8", "random_direction"]
ladder_margin = "0"
author = "researcher"
proposer_model = "provider/model-version"
knowledge_cutoff = 1759276800000 # UTC Unix milliseconds
source = "stable-source-identity"
first_open_ms = 1764547200000
bar_ms = 60000
bars = 400
development_sha256 = "<lowercase SHA-256 of development.json>"
holdout_sha256 = "<lowercase SHA-256 of holdout.json>"
```

The holdout contains the final ceiling of 30% of the declared bars. Each file
is a separate chronological JSON array of contiguous fixed-duration bars.
Each row has this shape.

```json
{"open":"0.105","signal":1,"fees":"0.0001","slippage":"0.0002","trade":{"side":1,"net_return":"0.0007"}}
```

This format supports one unit of exposure per signal and a fixed capital
denominator across both files. Opens are expressed in those normalized units.
At each bar's close, the signal is short (-1), flat (0) or long (1).
A nonzero signal enters at the next open and exits one open later.
`trade` belongs to the entry row and is null when there is no completed trade.
`fees` and `slippage` are nonnegative round-trip amounts applicable to either
side at that row, in the same units as the open. Both files warm up
independently, and trades cannot cross the split. The runner verifies the
archived trade side and net return against the exact open-to-open calculation.
The delayed replay applies the same checks to signals shifted one bar later
and must satisfy all six other gates.

Sample count, stressed profit, walk-forward, t and DSR use development data.
The purged splits score the fixed strategy across six sequential test blocks
with expanding training coverage. There is no refitting. The holdout starts at
its first archived bar. Each walk-forward evaluation window starts at the
earliest label input timestamp in its test block, including delayed-replay
lookback. A start strictly before the frozen proposer cutoff marks that gate
and the overall verdict `CONTAMINATED`. The report retains the metrics and the
affected windows as exploratory evidence. A start at the cutoff is eligible
for the normal checks. Owner-authorized reads still consume the holdout.
Prospective paper-forward data collected under frozen rules is clean for this
cutoff check. Statistical returns
include flat periods and Sharpe is per bar. The t-statistic uses an IID
reference. DSR uses the shared deflation benchmark with the unadjusted ledger
count and the IID null Sharpe variance of `1 / (observations - 1)`.
The required `beats-ladder` gate sums the candidate's net P&L across the same
six development test windows used by every rule. It compares that total with
the highest total from a single rule. The excess must strictly exceed the
declared nonnegative `ladder_margin`, in the archive's normalized P&L units.
Version 2 verdicts log the candidate and every rule's total and six window
values. The hypothesis funnel displays them alongside the gate status.

The list above is fixed for each declared source and bar cadence. SMA rules
trade the sign of the fast versus slow open average. Momentum compares the
current open with the open four bars ago. Mean reversion takes the opposite
side beyond one population standard deviation of the previous eight opens.
Breakout goes long above their high. Random direction uses a fixed seed and
trades each eligible bar. Rules may use earlier opens for warmup, enter only
at the next open, and close one open later. Every trade uses the archived
fee and slippage for its entry row. Always-long repeats that one-bar trade.
The ladder uses development data only. The one-bar delay remains a separate
control that applies the original six checks. Existing verdicts remain readable.

Keep prior trials in the same registry. Inherited counts without ledger
records are unsupported. The archive producer is responsible for causal
signal generation and complete costs. This version does not model funding,
variable sizing, multi-bar inventory or venue-specific fills. All verdicts
keep `live_eligible` false.

### Hypothesis journal and funnel

Write an idea before running its candidate gate. Supply a JSON object with
`id`, `run`, `hypothesis`, `rationale`, `failure_mode`, and `proposer_model`
as nonempty strings, and `knowledge_cutoff` as a positive UTC Unix millisecond
integer. The proposer model identifier and cutoff must match `[gate]` exactly.
Use the known cutoff for the exact proposing model and leave the attempt
blocked if the cutoff is unknown. Legacy journal records remain readable
with their original verdicts and display unavailable cutoff metadata. Use the same `run` label for every idea in a run or nightly cohort.
The journal uses the frozen gate declaration for inputs and its canonical
SHA-256 for deduplication, regardless of the idea's display ID or cohort.

```sh
glitch-lab ideas write idea.json study.toml registry.sqlite3
glitch-lab gate freeze study.toml registry.sqlite3 artifacts/
# Follow the existing owner-controlled holdout procedure before evaluating.
glitch-lab gate study.toml registry.sqlite3 artifacts/ development.json holdout.json
glitch-lab ideas funnel registry.sqlite3 > funnel.html
```

Use one shared registry across runs. A gate reserves the declaration and its
trial number before reading data. A failure or interrupted evaluation still
counts and prevents a rerun of the same declaration. Existing gate verdicts
and individual trial results count toward the shared trial total. Standalone
gate invocations remain supported and count toward that total. The funnel
groups journaled ideas only.

The read-only viewer serves `/funnel`. A successful development replay counts
as backtested. Each following bar counts ideas that reached the preceding
stage and cleared the named gate. The final bar also requires the sample-size
and one-bar-delay checks, so it matches the full validator verdict. Pending or
interrupted ideas remain visible, and every rejected idea lists its failed
checks. Review survivors manually. Live eligibility remains false.

### Offline Lab mock snapshot

Build the dashboard bundle, then seed a new directory and serve its registry.

```sh
pnpm --dir ../glitch-web install --frozen-lockfile --ignore-scripts
pnpm --dir ../glitch-web build
cargo run --locked --offline -p glitch-lab -- seed-mock /tmp/glitch-lab-mock
cargo run --locked --offline -p glitch-lab -- serve /tmp/glitch-lab-mock --web-dir ../glitch-web/dist
```

Open `/studies`, `/runs`, `/run/1`, `/funnel`, or `/ledger` on the Lab
listener. Seeding writes a marked SQLite registry, paper diagnostic inputs
and a study declaration. It requires a new or empty directory and uses no network.
The API advertises mock mode and the dashboard labels all mock Lab reports.
This snapshot contains synthetic evidence with live eligibility set to false.
The same root includes the bundled comparison, series quality and maker reports.

## Declare a factorial study

`glitch-lab declare study.toml registry.sqlite3 artifacts/` validates the plan,
prints the trial-axis arithmetic and `n_declared`, and freezes canonical JSON in
an existing artifact directory before appending its reference to the registry.
Use the same registry across the research program. A retry of the same
canonical declaration keeps the original timestamp. A changed declaration
requires a new study ID. The command does not start a run.

Add `[factorial]` to a study declaration to derive trial axes from its
pipeline layers. For example, this plan yields 2 × 2 = 4 cells.

```toml
id = "trend-or-breakout"
splitter = "chronological"
cost_cases = ["base", "stress"]
delays = ["0", "1"]
controls = ["flat"]
thresholds = { min_trades = "30" }

[factorial]
trial_layers = ["probability"]
max_cells = 20

[grid]
market = ["BTC", "ETH"]

[layers.probability]
primary = "trend"
challengers = ["breakout"]
guards = ["bounds"]
```

Each listed layer contributes its primary and challengers. Guards and
unlisted primaries apply across cells. Costs, delays and controls do not
multiply trials. Other axes such as `market` come from `[grid]`. The example's
cells are BTC/breakout, BTC/trend, ETH/breakout, and ETH/trend in that order.
An optional `declared_trials` acts as an assertion. The validator checks
`max_cells` and the existing 100,000-cell hard limit before expansion.
Supplemental cells remain available in the legacy explicit-grid format.

The factorial declaration checks the structure and freezes technique names.
Technique catalog metadata, dataset requirements, and staged selection links
are still tracked in #138.

### Declared-study leaderboard

```sh
glitch-lab leaderboard study.toml registry.sqlite3 scores.json
glitch-lab leaderboard study.toml registry.sqlite3 scores.json --sort metric --top 5 --format html
```

The leaderboard uses the declaration's canonical cell order and reads recorded
outcomes from the registry. The score archive is a JSON object with
`declaration_sha256`, `metric`, and `scores`. Each score has a `cell` object
mapping axis names to options, a decimal-string `value`, and an optional
`interval` object with decimal-string `low` and `high`. Only passed or rejected
cells can carry scores. The score archive must use a single metric and cost
basis, with higher values preferred for sorting. Score and interval provenance
are unverified.

Completed counts cover passed and rejected outcomes. Failed, unavailable,
untestable, and pending counts are reported separately. A study remains
`INCOMPLETE` while a declared cell has no recorded outcome. Sorted output
includes the full declared-plus-inherited trial count, even when truncated.
An unknown inherited count prevents sorting. Results are marked unadjusted.
Markdown is the default output, with HTML and JSON also available.

The Rust `Leaderboard::ablation(axis)` API requires a complete, fully scored
declaration. It reports exact decimal differences of matched cells that share
all other axis values. The difference is the later cell's score minus the
earlier cell's score in canonical declaration order.
