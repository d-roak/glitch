# Historical fixture diagnostics

The standalone `glitch-parity` test crate has its own lockfile and is outside
the main Cargo workspace. Its fixture adapter exercises integer accounting
over a bounded set of synthetic Polymarket inputs. The vectors were derived
from the legacy Python fee calculation. They document the behavior of that
harness. Current Rust accounting and risk changes require their own
regression coverage and relevant [golden fixtures](golden-fixtures.md).

Run `just parity-verify` to check the Rust adapter against committed vectors.
The former Python generator, determinism matrix, and mutation harness are
preserved in [the archive](https://github.com/glitch-trading/glitch-core/tree/python-final/tools/parity).

Preserve historical vectors with their source and parameters. Record useful
comparisons with earlier research and document any numerical differences.

The harness also checks the current paper fee reserve with generated inputs.
See the [hardening ledger](hardening-ledger.md) for historical reproduction.
