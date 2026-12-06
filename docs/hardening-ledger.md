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

Run the property offline:

```sh
cargo test --locked --offline --manifest-path crates/glitch-parity/Cargo.toml --test paper_fee_reserve
```

To replay the historical comparison, export each original revision with
`git archive` into a temporary directory. Copy this revision's parity
`Cargo.toml`, `Cargo.lock`, and `tests/paper_fee_reserve.rs` to the same paths
inside each export and run the command there. The path dependencies then
compile against each export's original paper preparation and market code.
