# Dashboard backtest evidence

The feeds supervisor records each dashboard attempt in a glitch Lab registry
before it hands the attempt to the paper replay sandbox. The sandbox receives
the same job-scoped input as before. It has no registry mount, connection or
credentials.

Run feeds with `--research-registry /path/to/registry.sqlite3` to use the same
registry as local Lab gates. Without this option, feeds uses `registry.sqlite3`
beside the jobs database. Mock feeds use a separate `mock-research.sqlite3` and
reject the override. Keep the jobs database and registry together when backing
up a feeds installation. The existing Compose services retain their mounts.
Export a settled snapshot with the native Rust Lab CLI while feeds is running:

```sh
glitch-lab export-snapshot /path/to/active/registry.sqlite3 /path/to/staging/registry.sqlite3
```

Use a separate, existing staging directory and a fresh destination filename.
SQLite takes a consistent backup of committed evidence, and the CLI verifies
stored payloads and hashes before publishing the file. Retry if the source is
busy. Each export is frozen at the backup point and includes the shared trial
count and strategy links. Exporting copies only the registry database. Keep any
referenced content-addressed artifacts available to the viewer.
Point the read-only Lab viewer at the snapshot and restart it to refresh.

Every reservation writes a run and a ledger entry in a single registry
transaction. The trial number is based on the same ledger calculation that
Lab gates use. Completion adds a separate record with the observed status and
data hash. A missing hash on a failed or cancelled run stays unknown. The
registry stores the submitted replay inputs and summary, while the jobs
database serves the detailed equity and fill series. These are paper replay
records and confer no gate verdict or live eligibility.

On first use the supervisor imports the retained jobs in backtest-ID order.
The old tables have no reservation timestamp, so registry timestamps reflect
import time. The original source and data hashes stay intact. Imports read the destination
ledger once per batch. Acknowledgements survive ordinary restarts and are
reconciled when the registry identity or acknowledged history changes.
New jobs receive a random attempt nonce so allocating the same job ID after
a restore creates a new trial. Legacy rows keep their original identity.
The supervisor checks the registered inputs before claiming replay, and a
restored copy of an already claimed or completed job cannot rerun it.
Conflicts quarantine the affected job locally as failed with a refusal reason.
Other jobs in the same import can still register and run. A job that was
running at startup is marked interrupted locally. Its reservation still
counts, but startup publishes no terminal event because the original
worker may still own the claim. A crash between the registry claim and
the local running state quarantines that job if it is picked up again. An HTTP 202 acknowledges the queued job. If the registry is
temporarily unavailable, the supervisor logs the pending import and retries
before handing any work to the sandbox.

`GET /api/strategies/{id}/runs` returns the linked registry runs and the global
trial total. `GET /api/strategies/{id}/evidence` also returns their ledger
records with their original payload text and hash. These endpoints continue to
serve evidence after a strategy is deleted. Lab's Runs and Ledger views display
dashboard records once their snapshot has been refreshed.

Use the offline Lab CLI to associate other evidence when a strategy is known.
Run it against the directory containing the same `registry.sqlite3` that
feeds uses. For example, link ledger record 17 to the `breakout` strategy:

```sh
glitch-lab link-strategy 17 --kind ledger --strategy breakout --home /path/to/registry-directory
```

Record IDs are local to the registry and to the chosen kind (`run`, `ledger`,
or `inspection`). A ledger link covers all events for that declaration,
including its funnel idea. Links are append-only and idempotent. Verify the
strategy ID and record before linking. The command records operator-supplied
associations and does not infer a match from names or timestamps.

The strategy's `/evidence` response includes `ideas` and `inspections` along
with `runs`, `ledger` and `n_trials_to_date`. Inspection and ledger rows
include their original payload text and hash. Linking evidence leaves the
global trial count and historical gate inputs intact.

## Hypothesis drafts and run notes

Open **Strategies → Gate status** to add or edit a hypothesis draft with a
rationale and failure mode. Drafts are stored in the feeds jobs database.
Two tabs editing the same draft use revision checks to prevent a silent
overwrite. Drafts enter the Lab funnel counts through the existing journal
workflow.

Select a dashboard backtest to add a run note. Corrections are additional
notes, and earlier notes remain visible. Notes follow the backtest attempt
and live beside the jobs database records. Keep that database when backing
up annotations and drafts. The same Host and Origin checks apply to these
writes as to strategy edits.
