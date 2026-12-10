# Forward paper evaluation

Replay a newly declared study offline into a new report file:

```sh
uv run glitch evaluate-forward --study reports/prospective-004 --output reports/prospective-004-evaluation.json
```

This reads the declaration and immutable observation files. It never reads a wallet, contacts an API or submits orders. The output directory must exist and the report file must not already exist. The Python interface is `quant.forward.evaluate_study(Path(...))`.

The old `prospective-001` and `prospective-002` studies predate the evaluator's cost and fill protocol. They are data-availability smoke tests, not predeclared performance experiments. They are rejected. Do not edit their declarations to qualify them.

The terminal-funding correction changed accounting code frozen by `prospective-003`. That study needs its original source version for replay. New collection examples use `prospective-004`; preserve all earlier declarations and start its evidence clock at its own declaration.

## Frozen experiment

The declaration includes the exact `FORWARD_PROTOCOL` and hashes of its implementation and collector dependencies. Changed code, costs or strategy rules require a new study. Replay refuses a mismatched implementation. Snapshots retain their declaration hash; the report includes every source-file SHA-256 so another operator can reproduce the report from the same files. These hashes are provenance checks, not externally timestamped proof that nobody edited a local study.

All 11 markets remain in the result, including failures. Each market has an independent 100 USDC paper account for `breakout_168_48`, flat, long and short. Base and stress accounts are separate too. These accounts are comparisons, not allocations from a shared 100 USDC wallet. Entries have a maximum 25 USDC modeled notional, rounded down to observed size precision. An entry below 10 USDC or beyond available cash including fees is refused. There is no compounding or leverage adjustment.

| Cost assumption | Native base | RWA base | Native stress | RWA stress |
| --- | ---: | ---: | ---: | ---: |
| Taker fee per fill | 4.5 bps | 9 bps | 9 bps | 27 bps |
| Adverse slippage per fill | 2 bps | 2 bps | 10 bps | 10 bps |
| Funding receipts | included | included | discarded | discarded |

These are frozen research assumptions, not assertions about an account's current fee tier. Public fee-scale metadata does not establish actual paid fees. No builder fee, liquidation engine, margin tier or queue model is inferred.

## State and arrival ordering

The first complete observation initializes indicator state from 180 closed hourly candles. It cannot fill a position. Channel entry uses the preceding 168 bars, exit uses the preceding 48, and both exclude the decision candle. Thereafter the breakout direction persists across observations, including when the rolling warmup diagnostic has reset to flat.

A target known after one complete observation can fill only against the next consecutive complete observation's book. Its source timestamp must be later than the previous observation's completion. The evaluator walks recorded depth on the appropriate side and adds adverse slippage. The whole size must be available; otherwise there is no fill. It does not interpolate missing books or backdate orders to candle opens. A reversal closes first and waits another observation before entering the opposite side, so it never consumes the same depth twice.

One observation per UTC hour is required. Duplicate hours and overlapping snapshots are errors. A missing hour or arrival gap over 62 minutes cancels pending instructions and permanently disqualifies the evidence. A partial market observation also cancels its pending instructions. Existing positions remain open; after a gap, new orders need a fresh consecutive complete pair. Newly recovered closed bars can update indicators and funding, never historical fills. A gap beyond retained history makes accounting incomplete and disables further fills.

Replay is deterministic and streams one snapshot at a time. Repeated candles and funding settlements must agree exactly; revisions are rejected. JSON schemas, source identities, market completeness, chronology and precision are validated again rather than trusting the collector's success flag. Symlinks and nonregular snapshot/declaration files are refused.

## Accounting boundaries

Fees are charged on entries and exits. Funding settles only for positions already open at the recorded event time and is charged once. Historical oracle prices are absent: funding debits use the corresponding candle high; credits use its low. This is a disclosed price proxy, not verified oracle accounting. Stress drops credits entirely.

The collector's closed-history window excludes the current hour. A funding event in that hour can therefore remain unobserved at the final book. `funding_coverage_through_arrival` and `actual_costs_verified` remain false. `closed_history_accounting_complete` describes only the recoverable closed-history ledger; it must not be read as complete real-world costs.

Funding is assigned to the position held at the event timestamp, even when its record arrives after that position closes. The evaluator updates cash and that closed position's net result without charging a later position. Closures within the latest unobserved funding hour remain provisional. `fully_accounted_closed_positions` counts only closures whose funding coverage is complete, and the minimum-30 gate uses that count.

Closed-position results include both fees and funding during the trade. Open positions remain censored and never count toward the required closed-position sample. Modeled liquidation equity marks their exit against available observed depth and reserves exit costs without pretending an exit happened. A partial final observation or unrecoverable funding gap yields null equity and returns. The report includes the last usable book timestamp and funding window end.

Cash or marked equity reaching zero permanently latches insolvency. Later prices cannot revive a failed account; its modeled equity becomes null. This is a conservative failure stop, not a simulation of Hyperliquid liquidation mechanics.

## What the output cannot establish

The study needs at least 90 days between its first and last observations and at least 30 closed breakout positions in every market and both cost cases. Flat/long/short controls are not required to manufacture 30 closures. The minimum duration and count are necessary conditions, not a profitability test. Gaps, refusals and incomplete markets remain visible.

RWA pricing sessions and oracle-source freshness remain unknown. Session-dependent claims cannot pass. `consistent_return_demonstrated` and `live_eligible` are always false. A positive modeled return, high historical win rate or successful command is not authorization for real trading. Longitudinal evidence and an authoritative RWA session source remain open work under [issue 21](https://github.com/glitch-trading/glitch-core/issues/21).
