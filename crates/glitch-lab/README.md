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
