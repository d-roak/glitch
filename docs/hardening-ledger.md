# Hardening ledger

## Polymarket paper fee reserve

| Revision | Result with the same generated property |
| --- | --- |
| [Pre-fix PR #251 commit](https://github.com/d-roak/glitch/commit/6476782f28e08d97834f0fc44699c87e7fe974f4) | Compiles and fails the exact reserve assertion. The smallest failing case is one share, a fee ceiling of 0.07, and exponent 1. It reserves 10.01750 USDC versus the expected 0.01751 USDC. |
| [Fix commit](https://github.com/d-roak/glitch/commit/747e0f621abcfb3fd00659bde8a0dc361f800698) | Passes all 512 cases with one 0.00001 USDC cash quantum per share. |
| [Squash merge of PR #251](https://github.com/d-roak/glitch/commit/293cc411b20775b0732266a9069abda4843c62d5) | Carries the fee-reserve fix into main. |
| Issue #273 coverage | Passes 512 seeded cases on current code. An integer oracle rounds the peak fee up before adding the per-share buffer, including fractional shares. |
| [PR #275 cash-cap coverage](https://github.com/d-roak/glitch/pull/275) | In the same 512 cases, preparation accepts the exact cap for limit notional plus fees and returns `CashCap` when the cap is 0.0000001 USDC lower. |

Run the property offline:

```sh
cargo test --locked --offline --manifest-path crates/glitch-parity/Cargo.toml --test paper_fee_reserve
```

To replay the historical comparison, export each original revision with
`git archive` into a temporary directory. Copy this revision's parity
`Cargo.toml`, `Cargo.lock`, and `tests/paper_fee_reserve.rs` to the same paths
inside each export and run the command there. The path dependencies then
compile against each export's original paper preparation and market code.

## Terminal paper funding and liquidation

[Issue #23](https://github.com/d-roak/glitch/issues/23) moved terminal
liquidation to the last covered candle open. The [property](../tools/tests/legacy_terminal_funding_test.py)
for [#277](https://github.com/d-roak/glitch/issues/277) tests that boundary with
synthetic long and short positions, signed funding rates, and a final close
that differs from the open. The test checks the funding amount, both fills,
and final equity with exact Decimal comparisons.

| Revision | Result with the same property |
| --- | --- |
| [Pre-fix `ac4b4b5`](https://github.com/d-roak/glitch/commit/ac4b4b586452adc39c3f295fe32f03ee1a2c497d) | Both cases fail. With funding at the terminal open, the fill still occurs at hour 3 at 81 USDC instead of hour 2 at 80 USDC. With funding one millisecond later, the engine charges 0.002 USDC instead of zero. |
| [Fix `690ae57`](https://github.com/d-roak/glitch/commit/690ae57f6863c224ebbb1e3eade9a527b378292b) and the frozen archive | Both cases pass. The engine settles funding at the terminal open before closing and excludes the event one millisecond later. |

Run against the current archive with `uv run --locked pytest tools/tests/legacy_terminal_funding_test.py`.
To replay the two historical revisions, run this from the repository root
after `uv sync --locked`:

```sh
test_python="$PWD/.venv/bin/python"
for rev in ac4b4b5 690ae57; do
    snapshot=$(mktemp -d)
    mkdir -p "$snapshot/legacy" "$snapshot/tools/tests"
    git archive "$rev" quant | tar -x -C "$snapshot/legacy"
    cp tools/tests/legacy_terminal_funding_test.py "$snapshot/tools/tests/"
    status=0
    (cd "$snapshot" && "$test_python" -m pytest -q tools/tests/legacy_terminal_funding_test.py) || status=$?
    printf '%s exit %s\n' "$rev" "$status"
done
```

The expected exit statuses are 1 (two accounting assertion failures) and 0
(two passes), respectively.
