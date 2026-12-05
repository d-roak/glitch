# Rust study evidence

Author a plan in TOML and load it with `glitch_lab::study::StudyDeclaration::from_toml`.
The parser freezes the plan as RFC 8785 JSON and hashes those exact bytes.
The trial count must equal the Cartesian product plus any explicit supplemental
cells. Put stress cases and controls evaluated inside each comparison in their own
fields. Put independently selectable variants on grid axes. Write exact decimal
thresholds as strings, and record the inherited count when its provenance is
known. The supplemental cells support predeclared uneven comparisons.

Open a `TrialLedger` with that declaration, a registry such as
`reports/lab/registry.sqlite3`, and an existing artifact root such as
`reports/lab/artifacts/`. This stores the canonical declaration before any result
can be recorded. Each declared cell gets one terminal outcome. Record failures,
unavailable inputs and untestable comparisons explicitly. On completion, export
the canonical snapshot under `docs/experiments/`. Use the audit snapshot to
inspect pending cells and rejected attempts during a study. Snapshots sort rows
by cell, preserve the order of rejections, and omit local paths and write times.

Register every read with `InspectionLedger` before exposing data. Use one registry
across related studies and identify the same underlying feed consistently across
dataset copies, revisions and aliases. The gate uses half-open UTC millisecond
windows. An owner action releases the exact sealed interval for a single read.
The first committed grant consumes that seal even if the caller crashes before
reading the data. SQLite serializes the authorization and event append.

The library trusts the embedding process to supply an authenticated owner
identity, enforce the read gate at all data entry points and resolve dataset
aliases. The badge function likewise takes evidence supplied by its caller.
The runner must bind the successful access, declaration freeze time, code
identity and data provenance to a run. Keep live eligibility false.

The two `*-trial-plan.toml` files transcribe historical comparison identities.
Tests check 140 batch cells and 42 replication comparisons against the original
records, including unavailable and untestable comparisons in replication.
The batch's unavailable SP500 input is still documented in the original records
outside the 140 table rows. These files establish ledger parity on reused
history. The original reports remain the source for metrics, rule adaptations,
input provenance and code hashes.
