# Python golden fixtures

The committed vectors give a Rust port concrete inputs and expected results
from Python. The exporter runs offline, with the CPython decimal context set to
28 digits and half-even rounding by default. Local contexts in the production
functions retain their own precision and rounding. Run from the repository root
with the locked development dependencies and Python 3.12.

```sh
uv sync --locked --python 3.12
uv run python -m tools.golden.export risk
uv run python -m tools.golden.export paper
uv run python -m tools.golden.export statistics
uv run python -m tools.golden.export polymarket
uv run python -m tools.golden.export data
uv run python -m tools.golden.export tick_schema
uv run python -m tools.golden.export experiments
uv run python -m tools.golden.rounding_sites
uv run python -m tools.golden.export verify --base origin/main
```

The allowlist in [record.py](../tools/golden/record.py) wraps calls from the
existing pytest tests and runs additional fixed boundary vectors. Each call
records the pytest node ID or generated edge name, the call ordinal, the Python
function, and bound inputs including defaults. Successful cases contain
`expected`, where JSON null represents a Python `None` return. A rejected
case carries an exception class code and the observed message. Decimals,
including invalid Decimal inputs such as NaN, retain their exact string form.
JSON arrays represent tuples and frozensets, and timestamps use ISO 8601.
Invalid nonfinite float inputs use a tagged object such as
`{"nonfinite_float":"nan"}`. JSON itself contains no nonfinite numbers.

The two bulky tick-schema cases for oversized UTF-8 frames and oversized trade
batches run in regular pytest. Their raw inputs are deferred to the on-demand
vector set in #167. Experiment fixtures package the five existing result files
with their original content and file digests. The experiment manifest source
hash identifies the packaging checkout. The embedded results retain their
original provenance and were not replayed.

Each snapshot has a sequential filename with its SHA-256. The manifest records
the checkout commit and a source hash over the canonical map of source path to
individual file SHA-256. A repeated export with the same vectors and source is a
no-op. To record a deliberate change, commit the source changes first, and
rerun with `--reason "explanation of the change"`. Commit the new snapshot and
the appended manifest entry together. Pytest verifies canonical encoding, file digests, and the 5 MB cap. Run
`verify --base origin/main` in a full checkout to additionally verify the prior
manifest prefix. The current CI checkout is shallow, so it only runs the pytest
checks. Exporters serialize manifest updates.

The rounding inventory runs the existing `quant` suite with `Inexact` trapped
during each test call. It groups directly raised and explicitly chained
`Inexact` failures by the innermost production source line. A test can
contribute only its first escaping trap, and independently constructed decimal
contexts retain their own trap settings. A failure unrelated to `Inexact`
aborts the export. The current count is stored in
[rounding-sites.json](../golden/rounding-sites.json). The initial snapshot measured 197 failures, and the snapshot refreshed against
the Rust workspace and binding changes measured 201. The issue's earlier
scratch count of 199 remains unverified.
