# Dashboard backtest evidence

The feeds supervisor records each dashboard attempt in a Glitch Lab registry
before it hands the attempt to the paper replay sandbox. The sandbox receives
the same job-scoped input as before. It has no registry mount, connection or
credentials.

Run feeds with `--research-registry /path/to/registry.sqlite3` to use the same
registry as local Lab gates. Without this option, feeds uses `registry.sqlite3`
beside the jobs database. Mock feeds use a separate `mock-research.sqlite3` and
reject the override. Keep the jobs database and registry together when backing
up a feeds installation. The existing Compose services retain their mounts.
Point the read-only Lab viewer at a settled snapshot of the chosen registry
and restart the viewer to refresh it.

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
