# Rust development

Install Rust with rustup from the repository root. [The toolchain pin](../rust-toolchain.toml)
selects Rust, rustfmt, and Clippy. Use Python 3.12 or later within the range in
[the project metadata](../pyproject.toml) and the CI pin of uv 0.10.9.
Install cargo-nextest, cargo-deny, and cargo-audit alongside the pinned
toolchain. The Python research wheel uses PyO3 and maturin with the Python
3.12 stable ABI.

## Dependency allowlist v1

The [owner's decisions in #161](https://github.com/glitch-trading/glitch-core/issues/161)
approve the following dependencies by role. Prefer the standard libraries and
existing workspace crates. Record an owner decision in an issue before adding
a dependency outside the allowlist or introducing a new dependency to a
money-path crate. Review feature flags and transitive dependencies as well as
direct dependencies.

| Area | Approved dependencies |
| --- | --- |
| Core | serde, serde_json, thiserror, tracing, tracing-subscriber, sha2, hex, rusqlite (bundled), flate2, toml, clap, rand_chacha, indexmap |
| Exact decimals | dec, the selected backend |
| Python bindings and data interchange | PyO3, maturin, pyo3-arrow, optional Rust numpy bindings, Arrow with minimal features |
| Network, confined to collection, execution and the `glitch-host` Docker socket reader | tokio, reqwest with rustls (`glitch-host`: blocking over a local Unix socket, no TLS), tokio-tungstenite, rustls |
| Execution only | alloy for signing and EIP-712, secrecy, zeroize |
| Tests and tooling | proptest, insta, cargo-nextest, cargo-deny, cargo-audit |

Python packages numpy, pyarrow, polars, and duckdb are permitted only in the
optional `glitch[research]` extra, outside money paths and the core wheel.
The hourly study uses PyArrow through this extra. Use minimal venue-specific Rust signers under the
approved execution design. The Polymarket SDK is outside the allowlist.

The [per-chain MEV scope ADR](adr/mev-execution-scope.md) keeps Alloy
execution-only, including its primitives and encoding crates. Foundry is
scoped to isolated searcher contract compilation and fork tests under #763.

[Cargo deny](../deny.toml) checks crate advisories, licenses, sources, and
dependency bans. The [boundary tests](../tools/boundary/dependencies_test.py)
check crate dependency isolation. The
[source marker allowlist](../tools/boundary/rust-allowlist.toml) governs
file-specific exceptions to the source checks for execution and CLI wiring.

## Checks

| Where | Command or check | Coverage |
| --- | --- | --- |
| Local pre-push | `just verify` | Locked Python sync, Ruff, strict mypy, pytest and package build. Rust formatting, Clippy with warnings denied, offline nextest and doctests, cargo-deny, fixture checks, binding-wheel audit and the Polymarket accounting check. |
| Local dependency audit | `just audit` | pip-audit and cargo-audit. |
| Standalone fixture checks | `just parity-verify` | Checks the Rust adapter against committed synthetic vectors. See [fixture diagnostics](parity.md). |
| Hosted CI | [CI / verify](../.github/workflows/ci.yml) | Python checks, package build, and pip-audit on pull requests and pushes to main. Run the full Rust checks locally. |

The repository documents `just verify` as a pre-push check. It does not install
a Git hook. A Rust module becomes authoritative once its tests, Clippy,
cargo-deny, and dependency audit pass. Update relevant regression tests and
golden fixtures alongside accounting or risk changes. Keep committed evidence
and existing fixture history intact. Verification uses public or synthetic
fixtures and never submits orders or needs trading credentials.
