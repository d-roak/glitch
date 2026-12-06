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

## Frozen EMA(3) cutoff

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| A minute-aligned JSON float passed cutoff alignment and reached candle slicing. | [Issue #46](https://github.com/d-roak/glitch/issues/46), [PR #60](https://github.com/d-roak/glitch/pull/60), [regression tracking #276](https://github.com/d-roak/glitch/issues/276) | [`test_ema_requires_integer_milliseconds_even_at_valid_cutoffs`](../tools/tests/legacy_ema_cutoff_test.py) | [`68e8cdd`](https://github.com/d-roak/glitch/commit/68e8cdd9df88cdaedc0a38aac05352295013cc9b) raises a slicing `TypeError` at 1,800,000.0 ms in place of the required validation error. | [`d07cb6d`](https://github.com/d-roak/glitch/commit/d07cb6dd4b950d1c82584703c0a2f5a184cabe6e) and the frozen evaluator reject the float and accept the corresponding integer. |

Run with `uv run --locked pytest tools/tests/legacy_ema_cutoff_test.py`.
For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.
