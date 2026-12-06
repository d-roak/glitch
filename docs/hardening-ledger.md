# Hardening ledger

## Terminal paper funding

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The terminal position stayed open beyond the final covered open. | [Issue #23](https://github.com/d-roak/glitch/issues/23), [regression tracking #277](https://github.com/d-roak/glitch/issues/277) | [`test_terminal_exit_charges_funding_only_while_position_is_open`](../tools/tests/legacy_terminal_funding_test.py) | [`ac4b4b5`](https://github.com/d-roak/glitch/commit/ac4b4b586452adc39c3f295fe32f03ee1a2c497d) charges 0.0025 USDC one millisecond after the terminal open, and liquidates at the uncovered candle end even with funding at the open. | [`690ae57`](https://github.com/d-roak/glitch/commit/690ae57) and the frozen evaluator settle funding at the final open, liquidate there, and charge nothing for the later event. |

Run with `uv run --locked pytest tools/tests/legacy_terminal_funding_test.py`.
For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.

## Polymarket paper fee reserve

| Revision | Result with the same generated property |
| --- | --- |
| [Pre-fix PR #251 commit](https://github.com/d-roak/glitch/commit/6476782f28e08d97834f0fc44699c87e7fe974f4) | Compiles and fails the exact reserve assertion. The smallest failing case is one share, a fee ceiling of 0.07, and exponent 1. It reserves 10.01750 USDC versus the expected 0.01751 USDC. |
| [Fix commit](https://github.com/d-roak/glitch/commit/747e0f621abcfb3fd00659bde8a0dc361f800698) | Passes all 512 cases with one 0.00001 USDC cash quantum per share. |
| [Squash merge of PR #251](https://github.com/d-roak/glitch/commit/293cc411b20775b0732266a9069abda4843c62d5) | Carries the fee-reserve fix into main. |
| Issue #273 coverage | Passes 512 seeded cases on current code. An integer oracle rounds the peak fee up before adding the per-share buffer, including fractional shares. |
| [PR #275 cash-cap coverage](https://github.com/d-roak/glitch/pull/275) | In the same 512 cases, preparation accepts the exact cap for limit notional plus fees and returns `CashCap` when the cap is 0.0000001 USDC lower. |

## Malformed replication market input

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| An invalid cached market aborted the entire replication. | [PR #48](https://github.com/d-roak/glitch/pull/48), [regression tracking #280](https://github.com/d-roak/glitch/issues/280) | [`test_malformed_market_does_not_discard_other_replication_trials`](../tools/tests/legacy_replication_input_test.py) | [`0de7402`](https://github.com/d-roak/glitch/commit/0de740246f343fabdc5c62d77ae5362584906298) raises `ValueError` on a BTC cache containing JSON `null`, before producing trial results. | [`c0fc95a`](https://github.com/d-roak/glitch/commit/c0fc95a585cade17f011e0c413bc87129ba851e9) and the frozen runner retain every declared trial, mark the malformed market untestable, and complete the valid ETH trials. |

Run with `uv run --locked pytest tools/tests/legacy_replication_input_test.py`.
For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.

## Paper fee reserve replay

Run the property offline:

```sh
cargo test --locked --offline --manifest-path crates/glitch-parity/Cargo.toml --test paper_fee_reserve
```

To replay the historical comparison, export each original revision with
`git archive` into a temporary directory. Copy this revision's parity
`Cargo.toml`, `Cargo.lock`, and `tests/paper_fee_reserve.rs` to the same paths
inside each export and run the command there. The path dependencies then
compile against each export's original paper preparation and market code.

## Frozen EMA(3) cutoff

| Revision | Result with the same Hypothesis property |
| --- | --- |
| [Pre-fix commit](https://github.com/d-roak/glitch/commit/68e8cdd9df88cdaedc0a38aac05352295013cc9b) | 3 failed. At minute 30, the aligned float `1800000.0` and `Decimal('1800000')` both fail the exception-type assertion because slicing raises `TypeError`. The fractional float `1800000.5` fails the message assertion because the alignment check rejects it. |
| [Type-check fix](https://github.com/d-roak/glitch/commit/d07cb6dd4b950d1c82584703c0a2f5a184cabe6e) | 3 passed. The evaluator raises the integer-timestamp `ValueError` for all three representations. |
| Frozen evaluator on current main ([fix shipped in PR #60](https://github.com/d-roak/glitch/pull/60)) | 3 passed. The generated examples also verify that the corresponding integer cutoffs select a window starting 30 minutes earlier. |

The property uses a synthetic hour of candles and makes no exchange requests.
With the locked development environment already installed, run it offline:

```sh
uv run --offline --no-sync pytest -q tools/tests/ema3_cutoff_test.py
```

To replay the historical comparison, run this from the repository root with
`rev` set to either historical commit above. The same test imports the original
`quant` sources from the temporary export.

```sh
replay=$(mktemp -d)
mkdir -p "$replay/legacy" "$replay/tools/tests"
git archive "$rev" quant | tar -x -C "$replay/legacy"
cp tools/tests/ema3_cutoff_test.py "$replay/tools/tests/"
uv run --offline --no-sync pytest -q -c pyproject.toml "$replay/tools/tests/ema3_cutoff_test.py"
```
