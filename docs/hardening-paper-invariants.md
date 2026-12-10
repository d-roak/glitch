# Paper order preparation invariants

[The exact-arithmetic model](../tools/hardening/proofs/paper_fee_peak.smt2)
uses Z3 4.15.4. The interior price shape factor `p × (1 − p)` is
nonnegative and bounded by one quarter, and that upper bound is preserved
after raising it to any supported fee exponent from 1 through 4. Both
applicability checks returned `sat` and both negated bounds returned
`unsat`. The peak bound covers unrounded fees at a fixed fee-rate ceiling.

Two offline Rust reproductions identified boundary issues.

| Invariant | Result |
| --- | --- |
| The fee reserve covers maker fragmentation. | **Counterexample under independent upward rounding.** The Z3 witness and Rust probe agree. One share priced at 0.50 USDC with rate 0.07 and exponent 1 reserves 0.01751 USDC in fees. Rounding three 0.01-share fills and one 0.97-share fill independently yields 0.01752 USDC. The aggregate book can report the same one share. [Issue #387](https://github.com/glitch-trading/glitch-core/issues/387) has the minimal repro. |
| A buy on a flat paper account fits its declared total position cap. | **Counterexample.** `prepare_order` accepts a two-share buy with a declared total cap of one share. The test reaches the normal paper preparation API and uses no execution client. [Issue #388](https://github.com/glitch-trading/glitch-core/issues/388) has the minimal repro. |

The fragmentation witness models the repository's `fee_for` function
applied separately to each fragment. Venue aggregation and actual
execution are outside the model. The share-cap repro covers the local
order and its declared limit. It does not infer a live account position.

The Rust paper preparation fix for #387 rounds the peak fee for a
0.000001-share unit and multiplies it by the number of such units in the
order. Any grouping of those units into larger fills can only reduce the
sum of the rounded fees. At the fee rate and exponent in the witness,
the resulting reserve is 10 USDC per share. This is a conservative
paper cash requirement under independently rounded six-decimal fills.
