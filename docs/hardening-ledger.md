# Hardening ledger

These historical recipes use the pre-removal layout. Start from the
[historical harness checkout](python-archive.md#python-core-archive), which
contains the harnesses and dependency lock. The `python-final` tag contains the
original Python source under `quant/`. The `legacy/` paths below refer to the
historical checkout or temporary replay directories.

## Installed synthetic lab report

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The installed Polymarket synthetic report required an unshipped research package. | [PR #252](https://github.com/glitch-trading/glitch-core/pull/252), [tracking #361](https://github.com/glitch-trading/glitch-core/issues/361) | [`test_installed_synthetic_report_runs_outside_checkout`](../python/tests/operator_cli_test.py) | [`44c601f`](https://github.com/glitch-trading/glitch-core/commit/44c601f1972523ea5a5aa879d24617e04e94cf9c) exits 2 and reports that it requires the research checkout. | [`32487f3`](https://github.com/glitch-trading/glitch-core/commit/32487f3c4c55656c12950f2518028dd5de70758b) writes a synthetic-only report to each generated local path without `quant`. |

For historical replay, export each revision in isolation, build its installed
wheel with `uv build --offline --wheel --package glitch`, and install the
wheel with pytest 9.0.3 and Hypothesis 6.170.29 in a separate Python environment.
Copy the test file outside the source checkout and run
`python -I -m pytest -q operator_cli_test.py -k installed_synthetic_report`.
The child interpreter blocks sockets and checks that `quant` is absent.

## Durable journal halt

[Issue #41](https://github.com/glitch-trading/glitch-core/issues/41) and [PR #55](https://github.com/glitch-trading/glitch-core/pull/55)
introduced the durable halt check. [The generated property](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_journal_halt_test.py)
checks admission on a clean journal, writes a halt using the historical SQLite
schema, then reopens the same file. Reduce-only admission still succeeds.
Exposure-increasing admission must raise the explicit halt error.

| Revision | Result |
| --- | --- |
| [Parent `0e780e7`](https://github.com/glitch-trading/glitch-core/commit/0e780e787f722b82998174a70b193743889aecd4) | Fails with `DID NOT RAISE SubmissionError`. Exposure-increasing admission returned normally despite the persisted halt. |
| [Fix `ab929dc`](https://github.com/glitch-trading/glitch-core/commit/ab929dc44bdf9978165b35b95dbdc3bd797876b9) and frozen legacy | Both pass the same 24 deterministic cases. |

Run the archived test with `uv run --locked pytest tools/tests/legacy_journal_halt_test.py`.
To replay a historical revision in isolation, run from the repository root
after installing the locked development dependencies:

```sh
revision=ab929dc  # Use 0e780e7 for the expected failure.
replay=$(mktemp -d)
property=tools/tests/legacy_journal_halt_test.py
mkdir -p "$replay/legacy" "$replay/tools/tests"
git archive "$revision" quant | tar -x -C "$replay/legacy"
cp "$property" "$replay/$property"
uv run --locked pytest -q --tb=short "$replay/$property"
```

## Archived percentage sizing and position caps

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| Percentage sizing contributed zero quantity to the account-wide position check. | [Issue #15](https://github.com/glitch-trading/glitch-core/issues/15), [tracking #394](https://github.com/glitch-trading/glitch-core/issues/394) | [`test_account_cap_applies_to_percentage_sizing`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_percentage_sizing_test.py) | [`4acb192`](https://github.com/glitch-trading/glitch-core/commit/4acb192c5338f7d2c5773039dd73334bc423ef66) accepts 1% of 10,000 USDC against a 99 USDC position cap. | [`fb2ba88`](https://github.com/glitch-trading/glitch-core/commit/fb2ba88) and frozen legacy reject the same projected notional and accept it at an equal cap. |

For the retired replay, build the local risk probe in a scratch directory.

```sh
snapshot=$(mktemp -d)
git archive 4acb192 risk libs/core | tar -x -C "$snapshot"
git show 4acb192:Cargo.toml | sed '/^members = \[/,/^\]$/c\members = ["libs/core", "risk"]' > "$snapshot/Cargo.toml"
mkdir -p "$snapshot/risk/src/bin"
cp tools/hardening/retired_sizing_probe.rs "$snapshot/risk/src/bin/"
cargo build --offline --manifest-path "$snapshot/Cargo.toml" --bin retired_sizing_probe
GLITCH_RETIRED_SIZING_PROBE="$snapshot/target/debug/retired_sizing_probe" python -m pytest tools/tests/legacy_percentage_sizing_test.py
```

For the passing historical revision, export `fb2ba88`'s `quant/` to
`legacy/`, copy the property to `tools/tests/`, and run it without
`GLITCH_RETIRED_SIZING_PROBE`. The current checkout runs the same property
against frozen legacy. Both implementations use a synthetic flat account.
The replacement API receives the already normalized exact quantity.

## Independent holdout fee stress

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The holdout report had no independent higher-fee stress case. | [Fix commit `9ca2d64`](https://github.com/glitch-trading/glitch-core/commit/9ca2d64e6b7a31108ab97c4c0acdcb38ecf2ad99), [tracking #288](https://github.com/glitch-trading/glitch-core/issues/288) | [`test_holdout_reports_independent_fee_stress`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_holdout_fees_test.py) | [`6a74b19`](https://github.com/glitch-trading/glitch-core/commit/6a74b196e92b15c85ba7226a70e7fd3e9e69f14c) raises `KeyError` on the missing fee-stress field. | `9ca2d64` and frozen legacy report the venue-specific stress floor and multiplier, increasing fees and reducing ending equity on a synthetic trading holdout. |

Run with `uv run --offline --no-sync pytest tools/tests/legacy_holdout_fees_test.py`.
For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.

## Archived fill accounting and daily loss

[Issue #15](https://github.com/glitch-trading/glitch-core/issues/15) reported these defects
before the tracker was replaced. [Tracking #391](https://github.com/glitch-trading/glitch-core/issues/391).

| Bug | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- |
| A repeated fill increased the position and charged the fee again. | [`test_duplicate_fill_leaves_quantity_and_fees_unchanged`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_pnl_regressions_test.py) | [`4acb192`](https://github.com/glitch-trading/glitch-core/commit/4acb192c5338f7d2c5773039dd73334bc423ef66) doubles one share and its 0.01 USDC fee. | [`fb2ba88`](https://github.com/glitch-trading/glitch-core/commit/fb2ba88) and frozen legacy preserve the first fill. |
| Covering a short omitted the realized trading gain. | [`test_covering_short_realizes_entry_minus_exit_less_both_fees`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_pnl_regressions_test.py) | `4acb192` realizes -0.02 USDC when a one-share short opened at 2 and closes at 1. | `fb2ba88` and frozen legacy realize 0.98 USDC in the same case. |
| The previous day's loss remained visible until another fill. | [`test_daily_loss_rolls_over_without_a_new_fill`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_pnl_regressions_test.py) | `4acb192` reports the earlier -0.01 USDC fee on the following day. | `fb2ba88` and frozen legacy return zero for a UTC date with no fills. |

For the historical failure, export `4acb192:risk/pnl_tracker.py` to
`risk/pnl_tracker.py` in a temporary directory. For the passing replacement,
export `fb2ba88`'s `quant/` to `legacy/`. In both directories copy the
property to `tools/tests/` and run it with pytest 9.0.3 and Hypothesis
6.170.29. The local adapter translates only constructor fields and result
accessors. Each accounting assertion is the same across versions.

## Terminal paper funding

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The terminal position stayed open beyond the final covered open. | [Issue #23](https://github.com/glitch-trading/glitch-core/issues/23), [regression tracking #277](https://github.com/glitch-trading/glitch-core/issues/277) | [`test_terminal_exit_charges_funding_only_while_position_is_open`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_terminal_funding_test.py) | [`ac4b4b5`](https://github.com/glitch-trading/glitch-core/commit/ac4b4b586452adc39c3f295fe32f03ee1a2c497d) charges 0.0025 USDC one millisecond after the terminal open, and liquidates at the uncovered candle end even with funding at the open. | [`690ae57`](https://github.com/glitch-trading/glitch-core/commit/690ae57) and the frozen evaluator settle funding at the final open, liquidate there, and charge nothing for the later event. |

Run with `uv run --locked pytest tools/tests/legacy_terminal_funding_test.py`.
For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.

## Committed journal permit identity

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| Recording an intent did not return a permit carrying its committed identity. | [PR #247](https://github.com/glitch-trading/glitch-core/pull/247), [tracking #376](https://github.com/glitch-trading/glitch-core/issues/376) | [`permit_binds_the_committed_intent_and_cannot_be_reissued`](../crates/glitch-journal/tests/permit_identity.rs) | [`793638e`](https://github.com/glitch-trading/glitch-core/commit/793638e2bf45495468c941fd874274c80805e7b4) returns unit and supplies no identity. | [`c6ad9f0`](https://github.com/glitch-trading/glitch-core/commit/c6ad9f05677fe803c3d65e1a6db17799d4eb2588) and current code return the exact committed identity and refuse reissue after reopening. |

Export both revisions, copy the property to the journal crate and add
`proptest = "1"` to its development dependencies. In the old export replace
the body of the local `committed_identity` adapter with
`journal.record(intent)?; Ok(None)` to reflect the old return type.
Run `PROPTEST_RNG_SEED=20261206 cargo test --offline -p glitch-journal --test permit_identity`.

## Polymarket paper fee reserve

| Revision | Result with the same generated property |
| --- | --- |
| [Pre-fix PR #251 commit](https://github.com/glitch-trading/glitch-core/commit/6476782f28e08d97834f0fc44699c87e7fe974f4) | Compiles and fails the exact reserve assertion. The smallest failing case is one share, a fee ceiling of 0.07, and exponent 1. It reserves 10.01750 USDC versus the expected 0.01751 USDC. |
| [Fix commit](https://github.com/glitch-trading/glitch-core/commit/747e0f621abcfb3fd00659bde8a0dc361f800698) | Passes all 512 cases with one 0.00001 USDC cash quantum per share. |
| [Squash merge of PR #251](https://github.com/glitch-trading/glitch-core/commit/293cc411b20775b0732266a9069abda4843c62d5) | Carries the fee-reserve fix into main. |
| Issue #273 coverage | Passes 512 seeded cases on current code. An integer oracle rounds the peak fee up before adding the per-share buffer, including fractional shares. |
| [PR #275 cash-cap coverage](https://github.com/glitch-trading/glitch-core/pull/275) | In the same 512 cases, preparation accepts the exact cap for limit notional plus fees and returns `CashCap` when the cap is 0.0000001 USDC lower. |

## Additional historical Cargo path versions

[The generated manifest property](../tools/tests/historical_dependency_constraints_test.py)
covers six path dependencies repaired outside PR #250. [Tracking #367](https://github.com/glitch-trading/glitch-core/issues/367).

| Source | Dependency paths | Pre-fix revision | Fixed revision |
| --- | --- | --- | --- |
| [PR #248](https://github.com/glitch-trading/glitch-core/pull/248) | `glitch-exec-hl` to `glitch-num` and `glitch-risk` | `8e12a8c` | `13638c3` |
| [PR #252](https://github.com/glitch-trading/glitch-core/pull/252) | `glitch-cli` to `glitch-engine` | `44c601f` | `32487f3` |
| [PR #253](https://github.com/glitch-trading/glitch-core/pull/253) | `glitch-journal` to `glitch-num` | `78e8a6c` | `8b723de` |
| [PR #265](https://github.com/glitch-trading/glitch-core/pull/265) | `glitch-data` to `glitch-canon` and `glitch-polymarket` | `fc2dda2` | `b545318` |

For each row, copy the historical root manifest and affected crate manifest
into an isolated tree, along with this property. Run the property against the
listed edge or edges using
`test_historical_cargo_path_dependencies_have_version_constraints.hypothesis.inner_test(edge)`.
Every listed edge fails with an unversioned path dependency on its parent
and passes on the listed fix and current main.

## Archived reduce-only exits from flat

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The retired risk service approved a close intent that could create exposure on a flat account. | [Issue #15](https://github.com/glitch-trading/glitch-core/issues/15), [tracking #398](https://github.com/glitch-trading/glitch-core/issues/398) | [`test_reduce_only_exit_cannot_create_exposure_from_flat`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_reduce_only_flat_test.py) | [`4acb192`](https://github.com/glitch-trading/glitch-core/commit/4acb192c5338f7d2c5773039dd73334bc423ef66) accepts a one-share sell with `IntentKind::ClosePosition` against no position. | [`fb2ba88`](https://github.com/glitch-trading/glitch-core/commit/fb2ba88) and frozen legacy reject all generated buy and sell reduce-only exits against a flat account. |

Use the [retired risk probe setup](#archived-percentage-sizing-and-position-caps).
Make a separate copy of the Rust probe in the scratch workspace. Have it take
quantity and side, set the account position cap to 10,000, use `BaseQty`
and `IntentKind::ClosePosition`, and choose the given side. Build it
offline and set `GLITCH_RETIRED_REDUCE_ONLY_PROBE` to that executable.
Run `python -m pytest tools/tests/legacy_reduce_only_flat_test.py`.
For the replacement revision, export its `quant/` to `legacy/` and
run the property without that environment variable. The probe never
constructs an execution client or submits an order.

## Cached RWA report integrity

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| Resume accepted a cached RWA report after its fields had been changed. | [Fix commit `9ca2d64`](https://github.com/glitch-trading/glitch-core/commit/9ca2d64e6b7a31108ab97c4c0acdcb38ecf2ad99), [tracking #292](https://github.com/glitch-trading/glitch-core/issues/292) | [`test_resume_preserves_files_when_cached_report_differs`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_rwa_resume_test.py) | [`6a74b19`](https://github.com/glitch-trading/glitch-core/commit/6a74b196e92b15c85ba7226a70e7fd3e9e69f14c) does not raise on altered report metadata. | `9ca2d64` and frozen legacy reject changed authorization or slippage values and preserve all artifacts byte-for-byte. |

Run with `uv run --offline --no-sync pytest tools/tests/legacy_rwa_resume_test.py`.
For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.

## Archived reconciliation completion clock

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The journal marked reconciliation using request start, so an account snapshot taken during a slow lookup could appear newer than reconciliation. | [Issue #15](https://github.com/glitch-trading/glitch-core/issues/15), [PR #55](https://github.com/glitch-trading/glitch-core/pull/55), [tracking #383](https://github.com/glitch-trading/glitch-core/issues/383) | [`test_reconciliation_marker_uses_completion_time`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_reconciliation_completion_test.py) | [`0e780e7`](https://github.com/glitch-trading/glitch-core/commit/0e780e787f722b82998174a70b193743889aecd4) persists the start time with even a one millisecond response delay. | [`ab929dc`](https://github.com/glitch-trading/glitch-core/commit/ab929dc44bdf9978165b35b95dbdc3bd797876b9) and frozen legacy persist the later of request start and response completion. |

Export each revision's `quant/` to `legacy/` in a temporary directory, copy
the property under `tools/tests/`, and run it using pytest 9.0.3,
Hypothesis 6.170.29 and the archived Hyperliquid SDK pin 0.22.0. The order
status fixture is an in-process stub and the only persistent state is SQLite.

## Venue-qualified public account reads

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The public snapshot interface could not select the RWA dex and preserve its qualified symbols. | [Issue #42](https://github.com/glitch-trading/glitch-core/issues/42), [PR #56](https://github.com/glitch-trading/glitch-core/pull/56), [tracking #304](https://github.com/glitch-trading/glitch-core/issues/304) | [`test_public_snapshot_keeps_qualified_symbols_on_selected_dex`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_account_venue_test.py) | [`ab929dc`](https://github.com/glitch-trading/glitch-core/commit/ab929dc44bdf9978165b35b95dbdc3bd797876b9) rejects `venue` as an unexpected keyword before any request. | [`5024687`](https://github.com/glitch-trading/glitch-core/commit/5024687c166fec061c0c35505088c62edf346863) and frozen legacy use the selected dex for state, orders and mids, and preserve the generated qualified symbol in both positions and marks. |

For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis. The property
stubs the transport and uses synthetic account state and a synthetic binding.

## Archived backtest replacement

[Issue #13](https://github.com/glitch-trading/glitch-core/issues/13) describes the defects
in the original research submodule. Its gitlink is
`98eeff84f265e4ad50db83511a66fe805a691820`. The original module remains
unavailable, so **exact pre-fix replay is unverified**. All six cases in
[the generated suite](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_backtest_contracts_test.py)
pass on the original replacement `fb2ba88` and frozen legacy.

The [mutation reconstructions](../tools/hardening/reconstruct_backtest_defect.py)
each change a temporary copy of the fixed evaluator. They reproduce the
named failure mode without reconstructing the original module or its API.

| Reconstruction | Select with `pytest -k` | Observed failure |
| --- | --- | --- |
| `invalid-close` | `aligned_history[close]` | A close of −1 is accepted when exposure is zero. |
| `invalid-signal` | `aligned_history[signal]` | A target of 2.0 is accepted outside the allowed range. |
| `timestamp-gap` | `aligned_history[gap]` | A one-millisecond gap is accepted. |
| `unaligned-length` | `aligned_history[length]` | An extra signal is truncated and the run succeeds. |
| `insolvency-recovery` | `rejects_insolvency` | The run carries the short through negative equity and allows the later price decline to restore it. |
| `terminal-cost` | `one_interval` | Leaving out the final exit cost changes ending equity. |
| `undefined-metric` | `one_interval` | The one-period Sharpe ratio returns NaN instead of zero. |

Use pytest 9.0.3 and Hypothesis 6.170.29. Run each table row in a scratch
export, setting `mutation` and `selection` to the values shown.

```sh
replay=$(mktemp -d)
property=tools/tests/legacy_backtest_contracts_test.py
mkdir -p "$replay/tools/tests"
mkdir -p "$replay/legacy"
git archive python-final quant | tar -x -C "$replay/legacy"
cp "$property" "$replay/$property"
python -m pytest -q "$replay/$property"
cp "$replay/legacy/quant/backtest.py" "$replay/backtest.fixed.py"
python tools/hardening/reconstruct_backtest_defect.py "$mutation" \
  < "$replay/backtest.fixed.py" > "$replay/legacy/quant/backtest.py"
python -m pytest -q "$replay/$property" -k "$selection"  # Expected exit 1
```

## Malformed replication market input

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| An invalid cached market aborted the entire replication. | [PR #48](https://github.com/glitch-trading/glitch-core/pull/48), [regression tracking #280](https://github.com/glitch-trading/glitch-core/issues/280) | [`test_malformed_market_does_not_discard_other_replication_trials`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_replication_input_test.py) | [`0de7402`](https://github.com/glitch-trading/glitch-core/commit/0de740246f343fabdc5c62d77ae5362584906298) raises `ValueError` on a BTC cache containing JSON `null`, before producing trial results. | [`c0fc95a`](https://github.com/glitch-trading/glitch-core/commit/c0fc95a585cade17f011e0c413bc87129ba851e9) and the frozen runner retain every declared trial, mark the malformed market untestable, and complete the valid ETH trials. |

Run with `uv run --locked pytest tools/tests/legacy_replication_input_test.py`.
For a historical replay, export the revision's `quant/` into `legacy/` in a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.

## Public Polymarket depth query validation

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| Public book depth queries could accept invalid limits and nonpositive sizes. | [PR #251](https://github.com/glitch-trading/glitch-core/pull/251), [`7d02cb7`](https://github.com/glitch-trading/glitch-core/commit/7d02cb77c2c99e283abe584880d22afb227371a8), [tracking #299](https://github.com/glitch-trading/glitch-core/issues/299) | [`public_depth_rejects_prices_and_sizes_outside_their_domains`](../crates/glitch-parity/tests/depth_input.rs) | [`0893b09`](https://github.com/glitch-trading/glitch-core/commit/0893b09f80b0c399152b67c59aa9ce7f6b094dd1) accepts a sell limit of zero on a two-sided book. | `7d02cb7` and current code reject invalid prices and sizes and accept executable valid queries. |

To replay, export the revision with `git archive`, overlay the current
parity manifest, lockfile, and test at their original paths, and run
`cargo test --locked --offline --manifest-path crates/glitch-parity/Cargo.toml --test depth_input`.
Use a separate Cargo target directory for each historical revision.

## Exploratory replication classification

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The fifteen-minute baseline had no separate exploratory classification when it met the numerical gate. | [PR #48](https://github.com/glitch-trading/glitch-core/pull/48), [tracking #308](https://github.com/glitch-trading/glitch-core/issues/308) | [`test_exploratory_baseline_cannot_be_promoted_on_gate_status`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_exploratory_classification_test.py) | [`0de7402`](https://github.com/glitch-trading/glitch-core/commit/0de740246f343fabdc5c62d77ae5362584906298) has no evaluation classification field. Its reporting path inferred lead status solely from the numerical gate. | [`c0fc95a`](https://github.com/glitch-trading/glitch-core/commit/c0fc95a585cade17f011e0c413bc87129ba851e9) and frozen legacy give the synthetic exploratory trial the same classification for passing and failing gate outcomes. |

Historical replay uses the same archived `quant/` export into `legacy/`
and a copy of the test to `tools/tests/`, run with pytest and Hypothesis.

## Archived spot dust exclusion

The [whale report](experiments/whales-001.md) records that the original
analysis failed on an unrecognized `Spot Dust Conversion` row. The first
committed analyzer at `0de7402` already includes the correction and its
parent has no analyzer. **Exact pre-fix replay is unverified.** Both
[generated properties](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_spot_dust_test.py) pass on
`0de7402` and frozen legacy.

The [mutation reconstructions](../tools/hardening/reconstruct_spot_dust_defect.py)
run against a temporary copy of the fixed analyzer.

| Reconstruction | Select with `pytest -k` | Observed failure |
| --- | --- | --- |
| `unknown-direction` | `excluded_without` | Removing the direction from the allowlist reproduces the reported error. A dust row for `@0` raises `ValueError: Unknown fill direction` instead of being excluded while preserving native totals. |
| `missing-spot-guard` | `requires_a_spot_coin` | Removing the spot-identity check admits an invalid BTC dust record with a USDT fee into the non-USDC exclusions. This is a separate guard-sensitivity check. The historical report establishes only the unknown-direction failure. |

Use pytest 9.0.3 and Hypothesis 6.170.29. Run each table row in a scratch
export, setting `mutation` and `selection` to the values shown.

```sh
replay=$(mktemp -d)
property=tools/tests/legacy_spot_dust_test.py
mkdir -p "$replay/tools/tests"
mkdir -p "$replay/legacy"
git archive python-final quant | tar -x -C "$replay/legacy"
cp "$property" "$replay/$property"
python -m pytest -q "$replay/$property"
cp "$replay/legacy/quant/whale_analysis.py" "$replay/whale_analysis.fixed.py"
python tools/hardening/reconstruct_spot_dust_defect.py "$mutation" \
  < "$replay/whale_analysis.fixed.py" > "$replay/legacy/quant/whale_analysis.py"
python -m pytest -q "$replay/$property" -k "$selection"  # Expected exit 1
```

## Widening legacy paper-entry edge

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| Another clip could clear the tranche floor while repeating or narrowing the prior edge. | [PR #51](https://github.com/glitch-trading/glitch-core/pull/51), [tracking #363](https://github.com/glitch-trading/glitch-core/issues/363) | [`test_repeat_paper_clip_requires_strictly_wider_edge`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_paper_widening_test.py) | [`c204d86`](https://github.com/glitch-trading/glitch-core/commit/c204d86406003a1f0d779c4c473b12c8c0456fa7) accepts the second clip with both conservative probabilities at 0.80 and identical costs. | [`8ec6083`](https://github.com/glitch-trading/glitch-core/commit/8ec6083d8961fddc0c73bda62670396fd029207c) and frozen legacy reject unchanged or narrower edge and accept wider edge in the generated cases. |
| A legacy clip with no edge evidence could support a subsequent addition. | [PR #51](https://github.com/glitch-trading/glitch-core/pull/51), [tracking #363](https://github.com/glitch-trading/glitch-core/issues/363) | [`test_legacy_clip_without_edge_reserves_cash_but_blocks_a_followup`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_paper_widening_test.py) | `c204d86` accepts another clip after a legacy entry costing 2.00 USDC. | `8ec6083` and frozen legacy preserve the reserved cash and reject the follow-up. |

For historical replay, export each revision's `quant/` tree into
`legacy/` in a temporary directory, copy this property to `tools/tests/`
there, and run `python -m pytest tools/tests/legacy_paper_widening_test.py`
with pytest 9.0.3 and Hypothesis 6.170.29. The books and signals are synthetic.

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

## Archived waitlist verification view

| Bug | Source | Property | Pre-fix failure | Passing revision |
| --- | --- | --- | --- | --- |
| An already-verified signup still opened the pending verification panel. | [Fix `afa6f96`](https://github.com/glitch-trading/glitch-core/commit/afa6f968e32513e934da6066d9111281e6c4aa36), [tracking #396](https://github.com/glitch-trading/glitch-core/issues/396) | [`test_verified_signup_skips_pending_panel`](../tools/hardening/retired_waitlist_ui_test.py) | `afa6f96^` renders the pending panel for a verified acknowledgment. | `afa6f96` renders the verified panel for verified signups and the pending panel for unverified ones. |
| The verification link could not recover the signup email from the same browser. | `afa6f96`, [tracking #396](https://github.com/glitch-trading/glitch-core/issues/396) | [`test_verification_recovers_only_same_browser_signup_email`](../tools/hardening/retired_waitlist_ui_test.py) | `afa6f96^` always provides an empty email to the verification leaderboard. | `afa6f96` recovers the generated same-browser email, with the empty fallback for a separate browser. |

Set `GLITCH_HISTORICAL_ROOT` to an export containing
`webapp/components/landing/WaitlistFlow.tsx` and
`GLITCH_HISTORICAL_TYPESCRIPT` to the installed TypeScript 5.9.3
module directory. Run
`python -m pytest tools/hardening/retired_waitlist_ui_test.py`
with Node, pytest 9.0.3 and Hypothesis 6.170.29. The source probe executes
the archived component's handlers with stubbed hooks, in-memory storage
and synthetic responses. It checks which panel and leaderboard props
the component selects without starting the browser or a service.

## Whale report artifact links

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The whale report linked to artifact files absent from a clean checkout. | [PR #56](https://github.com/glitch-trading/glitch-core/pull/56), [`01a5796`](https://github.com/glitch-trading/glitch-core/commit/01a5796caaf5dc27d4cc8b05e96e3f1275f6862f), [tracking #301](https://github.com/glitch-trading/glitch-core/issues/301) | [`test_legacy_whale_report_does_not_link_to_an_unavailable_artifact`](../tools/tests/whale_report_links_test.py) | [`0de7402`](https://github.com/glitch-trading/glitch-core/commit/0de740246f343fabdc5c62d77ae5362584906298) links to the missing `whales-polymarket-001-evidence.json`. | `01a5796` and current main keep all four artifact names available to readers and contain no local link to an unavailable artifact. |

For a historical replay, export the revision's `docs/experiments/` into a
temporary directory, copy the property to `tools/tests/` there, and run it
with the current checkout's installed pytest and Hypothesis.

## Duplicate lab dependency key

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The lab manifest declared `glitch-stats` twice, preventing Cargo from reading it. | [PR #269](https://github.com/glitch-trading/glitch-core/pull/269), [tracking #371](https://github.com/glitch-trading/glitch-core/issues/371) | [`test_crate_manifest_keeps_unique_dependency_keys`](../tools/tests/historical_manifest_keys_test.py) | [`f77655b`](https://github.com/glitch-trading/glitch-core/commit/f77655be11455f09a1d9630c061003a2763e9448) raises `TOMLDecodeError: Cannot overwrite a value` on the explicit lab case. | [`325ac7f`](https://github.com/glitch-trading/glitch-core/commit/325ac7f60af526c89f98d892f1376de31c142075) parses the lab manifest and current main passes the generated crate manifest property. |

For a historical replay, export the revision's lab manifest into
`crates/glitch-lab/` in a scratch directory. Copy the property to
`tools/tests/` there and run it with pytest 9.0.3 and Hypothesis 6.170.29.

## Frozen EMA(3) cutoff

| Revision | Result with the same Hypothesis property |
| --- | --- |
| [Pre-fix commit](https://github.com/glitch-trading/glitch-core/commit/68e8cdd9df88cdaedc0a38aac05352295013cc9b) | 3 failed. At minute 30, the aligned float `1800000.0` and `Decimal('1800000')` both fail the exception-type assertion because slicing raises `TypeError`. The fractional float `1800000.5` fails the message assertion because the alignment check rejects it. |
| [Type-check fix](https://github.com/glitch-trading/glitch-core/commit/d07cb6dd4b950d1c82584703c0a2f5a184cabe6e) | 3 passed. The evaluator raises the integer-timestamp `ValueError` for all three representations. |
| Frozen evaluator on current main ([fix shipped in PR #60](https://github.com/glitch-trading/glitch-core/pull/60)) | 3 passed. The generated examples also verify that the corresponding integer cutoffs select a window starting 30 minutes earlier. |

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

## Historical parity verification wiring

| Bug | Source | Property | Pre-fix failure | Passing revision |
| --- | --- | --- | --- | --- |
| The parity crate shared the main Cargo workspace even though the binding source distribution omits its files. | [PR #212](https://github.com/glitch-trading/glitch-core/pull/212), [tracking #375](https://github.com/glitch-trading/glitch-core/issues/375) | [`test_parity_workspace_does_not_enter_the_binding_source_build`](../tools/hardening/historical_parity_wiring_test.py) | `2a4e471` leaves the parity member in the root wildcard workspace. | `b864b11` isolates the crate and its lockfile. Current main passes the same check. |
| Default Python test discovery omitted the historical parity suite. | [PR #212](https://github.com/glitch-trading/glitch-core/pull/212), [tracking #375](https://github.com/glitch-trading/glitch-core/issues/375) | [`test_python_parity_tests_participate_in_default_discovery`](../tools/hardening/historical_parity_wiring_test.py) | `b864b11` collects only the synthetic control test. | `a144289` collects the generated parity test and the control. |

Set `GLITCH_HISTORICAL_ROOT` to an export of the listed revision and run
the property file with pytest 9.0.3 and Hypothesis 6.170.29. Select the
workspace case with `-k parity_workspace` and the archived discovery case
with `-k default_discovery`. The latter runs pytest collection against the
revision's configuration and synthetic test files. The Rust check reads
only the manifests and lockfiles.

## Tick capture wall deadline

| Bug | Source | Property | Historical evidence |
| --- | --- | --- | --- |
| A paused monotonic clock can leave the collector running beyond its wall budget. | [Issue #33](https://github.com/glitch-trading/glitch-core/issues/33), [tracking #294](https://github.com/glitch-trading/glitch-core/issues/294) | [`test_wall_deadline_stops_capture_while_monotonic_clock_is_paused`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/hardening/legacy_tick_wall_deadline_test.py) | Passes on `690ae57` and frozen legacy. Removing the wall-time term in a temporary copy makes the test fail at the socket guard. This mutation is supplemental evidence. The original pre-fix `ticks.py` is absent from local Git objects and is required for a historical red run. The [capture declaration](experiments/ticks-001-provenance.json) records its SHA-256 as `dfcf9fa1555796e418c2bf16a51d4ed9970795345d757a13c53b08191c122328`. |

Use Python 3.12+ with pytest, Hypothesis and `websocket-client==1.9.2`, then
run `python -m pytest tools/hardening/legacy_tick_wall_deadline_test.py`.
The property isolates the capture clock and rejects any attempted socket
creation.

## Archived Polymarket journal checkpoint

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The local journal accepted acknowledgment evidence without a persisted submission checkpoint. | [PR #50](https://github.com/glitch-trading/glitch-core/pull/50), [tracking #366](https://github.com/glitch-trading/glitch-core/issues/366) | [`test_acknowledgment_requires_a_durable_checkpoint`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/hardening/legacy_polymarket_checkpoint_test.py) | [`68944e1`](https://github.com/glitch-trading/glitch-core/commit/68944e1c5ebad4b2152c8862364db1aac544ba16) accepts the generated acknowledgment immediately after preparation. | [`c204d86`](https://github.com/glitch-trading/glitch-core/commit/c204d86406003a1f0d779c4c473b12c8c0456fa7) and frozen legacy reject it before the checkpoint and persist it after the checkpoint. |

Use Python 3.12+ with pytest 9.0.3, Hypothesis 6.170.29 and the archived
import dependency `polymarket-client==0.10.0`. Run
`python -m pytest tools/hardening/legacy_polymarket_checkpoint_test.py`.
For a historical replay, export the revision's `quant/` tree into `legacy/`
in a temporary directory, copy the property to `tools/hardening/`, and run
the same command there. The property uses the SQLite journal directly.

## Archived tick gap reporting

[Issue #33](https://github.com/glitch-trading/glitch-core/issues/33) also requires the
offline report to expose observation gaps when the socket appears
continuous. [Tracking #400](https://github.com/glitch-trading/glitch-core/issues/400).
The [generated property](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_tick_gap_reporting_test.py)
passes on `690ae57` and frozen legacy. It uses synthetic quotes with
different receipt and source intervals but only one millisecond between
monotonic receipts. The report must retain both gap maxima and show no
recorded disconnect.

The [mutation reconstructions](../tools/hardening/reconstruct_tick_gap_defect.py)
remove one reported field each from a scratch copy. The receipt mutation
fails with the receipt gap absent and the source mutation fails with the
source gap absent. Each minimizes to a 250 ms receipt gap and a 1 ms
source gap. The first tracked summarizer already emits both fields.
**Exact pre-fix replay is unverified.** This evidence covers report
output and is separate from the capture deadline property above.

Set `counter` to `max_receipt_gap_ms` or `max_source_gap_ms`. Use
pytest 9.0.3 and Hypothesis 6.170.29.

```sh
replay=$(mktemp -d)
property=tools/tests/legacy_tick_gap_reporting_test.py
mkdir -p "$replay/tools/tests"
mkdir -p "$replay/legacy"
git archive python-final quant | tar -x -C "$replay/legacy"
cp "$property" "$replay/$property"
python -m pytest -q "$replay/$property"
cp "$replay/legacy/quant/tick_quality.py" "$replay/tick_quality.fixed.py"
python tools/hardening/reconstruct_tick_gap_defect.py "$counter" \
  < "$replay/tick_quality.fixed.py" > "$replay/legacy/quant/tick_quality.py"
python -m pytest -q "$replay/$property"  # Expected exit 1
```

## Polymarket paper collateral reservations

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The cash budget tracked only a total, so a retry could charge the same unresolved leg twice. | [Issue #90](https://github.com/glitch-trading/glitch-core/issues/90), [PR #266](https://github.com/glitch-trading/glitch-core/pull/266) | Once a leg has reserved its cost and fees, a duplicate admission leaves the remaining cash unchanged. | [`ae18d4f`](https://github.com/glitch-trading/glitch-core/commit/ae18d4f37c53e800f7810b1dee5756c60552da1b) accepts the second reservation. Two charges of 600,000 atoms reduce a balance of 1,200,000 atoms to zero. | [`5fbf38b`](https://github.com/glitch-trading/glitch-core/commit/5fbf38b4aabbdc806ba34d7c5e62ff7db417589e) and [`22fbaa6`](https://github.com/glitch-trading/glitch-core/commit/22fbaa66618d2b36f6ed74fb96f24f825da58ae0) reject the second reservation and leave 600,000 atoms available. |

The probe below runs the same cash assertion against each original module.
The adapter supplies a stable leg ID where the API accepts one. On the old
API it replays the same exposure because reservations had no identity. This
tests the in-memory offline budget. Verified venue finality and durable
storage are caller responsibilities.

```sh
replay=$(mktemp -d)
for rev in ae18d4f 5fbf38b 22fbaa6 4a67639; do
    git show "$rev:crates/glitch-risk/src/binary.rs" > "$replay/binary.rs" || break
    case "$rev" in
        ae18d4f)
            exposure='BinaryExposure::new(550_000, 50_000)'
            reserve='cash.reserve(leg)'
            ;;
        *)
            exposure='BinaryExposure::new(1_000_000, 550_000, 50_000)'
            reserve='cash.reserve(1, leg)'
            ;;
    esac
    cat > "$replay/probe.rs" <<RS
mod binary;
use binary::{BinaryExposure, PolymarketCollateral};

#[test]
fn retry_preserves_remaining_cash() {
    let mut cash = PolymarketCollateral::from_atoms(1_200_000);
    let leg = $exposure.unwrap();
    $reserve.unwrap();
    assert_eq!(cash.available_atoms(), 600_000);
    let _retry = $reserve;
    assert_eq!(cash.available_atoms(), 600_000);
}
RS
    rustc --edition=2024 --test -A dead_code "$replay/probe.rs" -o "$replay/probe" || break
    printf '%s\n' "$rev"
    "$replay/probe"
done
```

The [generated collateral tests](../crates/glitch-risk/tests/binary_retry.rs)
extend the retry check across leg IDs and exact cash, share and fee amounts.
With the old two-argument exposure constructor and unkeyed reservation
adapter, the same retry assertion fails on `ae18d4f`. Proptest shrank it to
one share atom priced at one cash atom, zero fees and two starting cash atoms.
The retry leaves zero instead of one cash atom. On `5fbf38b` and current code,
the rejection preserves the first debit. The current finality API also passes
the property that repeated unfilled finality releases the cash only once.

For [#296](https://github.com/glitch-trading/glitch-core/issues/296), the replay reproduced
the 600,000-atom second debit on `ae18d4f`. The cash assertion passed on
`5fbf38b`, `22fbaa6`, and the issue branch base `4a67639`.

The [binary ledger integration tests](../crates/glitch-risk/tests/binary_ledger.rs)
generate exact amounts, stable leg IDs, and retry counts. Each case funds a
second debit to expose a duplicate charge. The property checks that verified
no-fill cancellation restores the original balance once and keeps the leg ID
closed. Fixed cases cover bounded redemption and unchanged reservations after
invalid or overflowing credits.

## Insolvent replication controls

| Source | Property | Historical evidence |
| --- | --- | --- |
| [Issue #26](https://github.com/glitch-trading/glitch-core/issues/26), [#286](https://github.com/glitch-trading/glitch-core/issues/286) | [Generated long and short cases](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_replication_controls_test.py) preserve the candidate's return, block statistics and rejection reasons when a control becomes insolvent. | Both cases passed on the first fixed runner and on frozen legacy. Both failed under the mutation below. Exact pre-fix replay remains unverified. |

The expected pre-fix `replication.py` SHA-256 is
`1ef4ab06dc943c622067e07e19643282aa86dd3637f493b17bc67906daa74ad7`, from the
[original provenance](experiments/replication-001-provenance.json). The file
was unrecoverable from the available history and local archive. The parent of
[`690ae57`](https://github.com/glitch-trading/glitch-core/commit/690ae57f6863c224ebbb1e3eade9a527b378292b)
has no runner, and the versions in reachable history have different hashes.
The [#278 status update](https://github.com/glitch-trading/glitch-core/issues/278) also
records the missing snapshot directory and unsuccessful local blob search.

### Mutation run

The mutation adds one bare `raise` to the control-specific `ValueError`
handler in a temporary copy of `690ae57`. This reconstructs the known failure
mode: insolvency escapes the evaluator before it returns the candidate
results. The mutation uses the fixed runner as its base.

| Runner | Result with Python 3.12, pytest 9.0.3 and Hypothesis 6.170.29 |
| --- | --- |
| Fixed `690ae57` | 2 passed |
| Frozen `legacy/quant` | 2 passed |
| Mutated `690ae57` | 2 failed, pytest exit 1. Both minimized to severity 1 and raised `ValueError: insolvent paper account; simulation rejected` at control evaluation before returning the candidate. The long failed during funding settlement and the short during price marking. |

Reproduce from the repository root:

```sh
replay=$(mktemp -d)
mkdir -p "$replay/legacy" "$replay/tools/tests"
git archive 690ae57 quant | tar -x -C "$replay/legacy"
property=tools/tests/legacy_replication_controls_test.py
cp "$property" "$replay/$property"
run_property() {
    uv run --no-project --python 3.12 --with pytest==9.0.3 \
        --with hypothesis==6.170.29 pytest -q --tb=short "$1"
}
run_property "$property"
run_property "$replay/$property"
python3 - "$replay/legacy/quant/replication.py" <<'PYTHON'
from pathlib import Path
import sys

runner = Path(sys.argv[1])
source = runner.read_text()
handler = (
    "        except ValueError as error:\n"
    "            # Baseline failure must not erase the candidate's completed evidence.\n"
)
assert source.count(handler) == 1
runner.write_text(source.replace(handler, handler + "            raise  # Mutation: propagate the failed control.\n"))
PYTHON
run_property "$replay/$property"  # Expected exit 1, with both cases failing.
```

The historical bug census remains open. The initial inventory in #278 counts
94 closed issues and 90 merged PRs. Issue and PR metadata need to be checked
against fix diffs and runnable historical evidence before marking a bug covered.

## Durable legacy journal halt

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| A persisted halt did not block exposure admission after restart. | [Issue #41](https://github.com/glitch-trading/glitch-core/issues/41), [PR #55](https://github.com/glitch-trading/glitch-core/pull/55), [tracking #290](https://github.com/glitch-trading/glitch-core/issues/290) | [`test_persisted_halt_rejects_exposure_after_restart`](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/hardening/legacy_journal_halt_test.py) | [`0e780e7`](https://github.com/glitch-trading/glitch-core/commit/0e780e787f722b82998174a70b193743889aecd4) admits exposure despite the persisted halt. | [`ab929dc`](https://github.com/glitch-trading/glitch-core/commit/ab929dc44bdf9978165b35b95dbdc3bd797876b9) and frozen legacy reject exposure at each generated reopen and retain the reduce-only bypass. |

The probe seeds the same SQLite row on both revisions because the old writer
had no halt API. It calls journal admission directly with a synthetic
binding. It does not evaluate orders or create an execution client.

Use Python 3.12+ with pytest 9.0.3, Hypothesis 6.170.29 and the legacy SDK pin
`hyperliquid-python-sdk==0.22.0`. Run
`python -m pytest tools/hardening/legacy_journal_halt_test.py` in that
environment. For historical replay, export the revision's `quant/` into
`legacy/` in a temporary directory, copy the property to `tools/hardening/`
there, and run the same command against that path.

## Halted journal transitions

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| Acknowledgment and reconciliation could append events while the journal halt was active. | [PR #247](https://github.com/glitch-trading/glitch-core/pull/247), [tracking #362](https://github.com/glitch-trading/glitch-core/issues/362) | [`halted_journal_preserves_pending_history`](../crates/glitch-journal/tests/halted_transition.rs) | [`793638e`](https://github.com/glitch-trading/glitch-core/commit/793638e2bf45495468c941fd874274c80805e7b4) reopened with `[Pending, Accepted]` and `[Pending, Reconciled(Open)]` in the minimized case. | [`c6ad9f0`](https://github.com/glitch-trading/glitch-core/commit/c6ad9f05677fe803c3d65e1a6db17799d4eb2588) and current code reject both paths with `Halted` and preserve both histories across reopen. |

Export each revision separately, copy the property into its journal crate and
add `proptest = "1"` to the crate's development dependencies. At the old
revision replace the body of the local `record` adapter with
`journal.record(intent)`. The halt, state assertions and all generated
inputs stay the same. Run
`PROPTEST_RNG_SEED=20261206 cargo test --offline -p glitch-journal --test halted_transition`.

## Rust journal halt confirmation

| Bug | Source | Property | Pre-fix failure | Passing revisions |
| --- | --- | --- | --- | --- |
| The journal could clear an active halt without identifying the halt reviewed. | [PR #247](https://github.com/glitch-trading/glitch-core/pull/247), [`c6ad9f0`](https://github.com/glitch-trading/glitch-core/commit/c6ad9f05677fe803c3d65e1a6db17799d4eb2588), [tracking #314](https://github.com/glitch-trading/glitch-core/issues/314) | [`mismatched_review_preserves_the_active_halt`](../crates/glitch-journal/tests/halt_confirmation.rs) | [`793638e`](https://github.com/glitch-trading/glitch-core/commit/793638e2bf45495468c941fd874274c80805e7b4) clears the halt when presented with only an audit reason. Reopening returns no active halt. | `c6ad9f0` and current code reject a mismatched review, persist the active halt across reopen, and release it after matching confirmation. |

For a historical replay, export the revision, copy the test to the
journal crate, and add its `proptest = "1"` development dependency. On
the old revision, the local `release` adapter calls
`journal.release_halt(audit_reason)` because no reviewed-halt argument
exists. The assertions stay the same. Run
`cargo test --offline -p glitch-journal --test halt_confirmation`
with a separate target directory for each revision.

## Polymarket public depth queries

| Revision | Result with the same generated property |
| --- | --- |
| [Parent `0893b09`](https://github.com/glitch-trading/glitch-core/commit/0893b09f80b0c399152b67c59aa9ce7f6b094dd1) | Fails the decimal-error assertion. The shrunk buy case has a 0.01 bid and 0.02 ask, each with 0.01 shares. Limits of -0.01 and 0 return `Depth`; limits of 1 and 1.01 succeed. Quantities of -0.01 and 0 also succeed at the ask. |
| [Fix `7d02cb7`](https://github.com/glitch-trading/glitch-core/commit/7d02cb77c2c99e283abe584880d22afb227371a8) | Passes all 256 seeded cases. |
| [Regression #299](https://github.com/glitch-trading/glitch-core/issues/299) | The [workspace property](../crates/glitch-polymarket/tests/depth_queries.rs) checks both sides of each synthetic book, including exact available depth and a request one share cent above it. |

Run on the current checkout:

```sh
cargo test --locked --offline -p glitch-polymarket --test depth_queries
```

With the Rust dependencies cached, replay the same test from the repository root.
Each export uses its own build directory. Cargo adds the test dependency to the
exported lockfile while retaining the existing proptest version.

```sh
replay=$(mktemp -d)
crate=crates/glitch-polymarket
for rev in 0893b09 7d02cb7; do
    mkdir "$replay/$rev"
    git archive "$rev" | tar -x -C "$replay/$rev"
    cp "$crate/tests/depth_queries.rs" "$replay/$rev/$crate/tests/"
    printf '\n[dev-dependencies]\nproptest = "1"\n' >> "$replay/$rev/$crate/Cargo.toml"
    (
        cd "$replay/$rev" &&
        CARGO_TARGET_DIR="$replay/$rev/target" cargo test --offline -p glitch-polymarket --test depth_queries
    )
done
```

## Exploratory replication classification

| Source | Property | Pre-fix behavior | Fixed behavior |
| --- | --- | --- | --- |
| [PR #48](https://github.com/glitch-trading/glitch-core/pull/48), [issue #308](https://github.com/glitch-trading/glitch-core/issues/308) | [Generated cached trials](https://github.com/glitch-trading/glitch-core/blob/79b7b70a3bdc2ae1b57cc28b471e43eaa20df864/tools/tests/legacy_replication_classification_test.py) keep a completed 15-minute baseline exploratory whether its numerical gate passes or fails. Unavailable and untestable markets remain in the breadth denominator. | `0de7402` labels a passing baseline `historical_lead_only`. | `c0fc95a` and frozen `legacy/quant` report both gate outcomes as `exploratory_only` and exclude the baseline from historical leads. |

The property varies candle price moves, run length and which of BTC or ETH
receives the passing history. The runner aggregates generated five-minute
candles, applies its original base, stress and delayed evaluations, and writes
the resulting gate reasons and classifications. The other completed trial
fails the cost and delay gates. SOL has candles but lacks verified precision.
The other four baseline markets have no cached candles. All seven markets
count toward intended coverage, with two completed and zero historical leads.

Reproduce with Python 3.12+ from the repository root:

```sh
replay=$(mktemp -d)
property=tools/tests/legacy_replication_classification_test.py
run_property() {
    uv run --no-project --python 3.12 --with pytest==9.0.3 \
        --with hypothesis==6.170.29 pytest -q --tb=short "$1"
}
for revision in 0de7402 c0fc95a; do
    mkdir -p "$replay/$revision/legacy" "$replay/$revision/tools/tests"
    git archive "$revision" quant | tar -x -C "$replay/$revision/legacy"
    cp "$property" "$replay/$revision/$property"
    run_property "$replay/$revision/$property"
done
run_property "$property"
```

These synthetic inputs exercise reporting and gate handling on archived source.
The original market caches and frozen research results are outside this comparison.

## Frozen lab inputs and standalone wheel commands

[Tracking #318](https://github.com/glitch-trading/glitch-core/issues/318) adds
[regression tests](../tools/tests/historical_lab_repairs_test.py) to the
regular test suite and the installed-wheel check.

| Repair | Pre-fix behavior | Fixed behavior |
| --- | --- | --- |
| `f4a68e5` | Both input files on `ab609cf` differ from their original SHA-256 digests at `65f3b0e`. | Both digests match on `f4a68e5` and in the current frozen archive. |
| `ab609cf` | The Python CLI at `f608b6b` tries to import `quant` for `batch-parity`. | The wheel CLI rejects the checkout-only command with usage and exit 2. |
| `32487f3` | The Python CLI at `44c601f` tries to import `quant` for `research-polymarket`. | The native command writes a passing, live-ineligible synthetic report. |

The historical Python entry points run against the current native extension.
Each generated invocation starts in an empty directory with an import guard
for the checkout package and an audit hook for socket operations. For historical
replay, use the following commands with the named Git objects available. The
first revision in each pair should fail and the second should pass.

```sh
replay=$(mktemp -d)
property=tools/tests/historical_lab_repairs_test.py
for rev in f4a68e5^ f4a68e5; do
    mkdir -p "$replay/$rev"
    git archive "$rev" quant/batch.py quant/data.py | tar -x -C "$replay/$rev"
    GLITCH_FROZEN_ROOT="$replay/$rev" uv run --no-sync pytest -q "$property" -k frozen_sources
done
for pair in 'ab609cf parity' '32487f3 synthetic'; do
    set -- $pair
    for rev in "$1^" "$1"; do
        git show "$rev:python/src/glitch/lab/cli.py" > "$replay/cli.py"
        GLITCH_CLI_SOURCE="$replay/cli.py" uv run --no-sync pytest -q "$property" -k "$2"
    done
done
```
