# Historical fixture diagnostics

The standalone `glitch-parity` test crate has its own lockfile and is outside
the main Cargo workspace. Its fixture adapter exercises integer accounting
over a bounded set of synthetic Polymarket inputs. The vectors were derived
from the legacy Python fee calculation. They document the behavior of that
harness. Current Rust accounting and risk changes require their own
regression coverage and relevant [golden fixtures](golden-fixtures.md).

- `just verify` includes the committed vectors and determinism checks.
- `just parity` generates 100,000 synthetic cases per registered function in
  `target/parity/` and runs the larger fixture checks.
- `just parity-mutation` changes the fee rounding in an isolated copy of the
  legacy source and checks that the harness detects the known discrepancy.
  Build the fixture CLI with `just parity-verify` first.

Preserve historical vectors with their source and parameters. Record useful
comparisons with earlier research and document any numerical differences.
