# Architecture

Glitch uses Rust for the deterministic core and Python for strategy testing.
The [repository map](../AGENTS.md#repository-map) lists each crate. The
[Rust guide](rust.md) covers the toolchain, dependencies, and verification.

```text
Public data → bounded collector → validated datasets
Python techniques → signals → Rust engine → statistics
                                 ↓
TOML study declaration → Rust lab runner → append-only registry and ledgers
                                            ↓
                                 read-only reports and viewer
```

Techniques produce research inputs. Rust owns simulation, accounting, risk,
trial evidence, and registry writes. The binding exposes Rust operations to
Python. Research techniques use point-in-time inputs and have read-only access
to registry evidence. Study declarations use TOML and are hashed as canonical
JSON. New studies use SHA-256 manifests for their code and input provenance.
The registry lives at `reports/lab/registry.sqlite3`.

Money paths use exact decimals with explicit rounding. Venue conversions use
integer ticks and lots with exact round-trip validation. Accounting changes get
a new engine ID so historical results retain their original meaning.

## Venue and viewer boundaries

Hyperliquid execution is scoped to native perpetuals. Polymarket execution is
scoped to verified BTC/ETH/SOL up/down contracts with separate collateral and
credentials. The Rust venue execution crates are currently reserved boundaries. The order
journal persists intents and supports reconciliation. Order submissions must pass risk, persist intent before submission,
and reconcile unknown results by client ID. Commands default to read-only or
paper operation, and live eligibility stays false.

Public collection uses public inputs and has no access to signing credentials.
The lab and Python bindings stay independent of collectors, order journals,
and execution crates. The Rust results viewer reads existing research evidence
locally over loopback or an explicitly chosen tailnet address. It has no
accounts, outbound calls, wallet access, signing, or order submission. Only
the owner can unseal a holdout, and inspected data cannot become unseen again.

## Historical implementation

The former Python core lives in [the source archive](../legacy/FREEZE.md).
Keep historical declarations, results, ledgers, reports, and digests intact.
Use the archive manifest to check correspondence with the final Python source.
Earlier study digests can refer to an older source revision.
