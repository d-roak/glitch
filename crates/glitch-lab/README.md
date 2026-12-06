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

## Sequential study runner

Call `declare_study` to append an ordered list of explicitly enumerated cells and
obtain a registry run ID. Each cell binds one dataset record and an evaluator-owned
configuration. Include every planned case and its full configuration in the
list. Supply a SHA-256 identity for the evaluator and its dependencies on both
declaration and execution. Callers must compute this identity from the actual
implementation. The runner compares digests and cannot inspect a Rust closure.

Call `run_study` with that ID, the local catalog and paths for each dataset and
its provenance. The evaluator receives the exact verified dataset bytes and a
deterministic seed digest. Keep evaluation offline and free of side effects.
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
