# Multiple-testing diagnostics

Run `cargo run --locked -p glitch-lab -- multitest-report plan.json panel.json`
to print a read-only JSON report. Save the plan before evaluating outcomes. It
requires the complete ledger census in frozen tie-breaking order, including
failed attempts. The command consumes an explicit score export. It does not read
or modify the registry. A trial without scores makes the report unavailable.
Never fill missing scores with zeros or drop a trial to make the family runnable.

Example plan:

```json
{
  "trial_ids": ["trial-a", "trial-b"],
  "score_unit": "negative Brier loss in millionths",
  "benchmark": "even_probability",
  "cscv_blocks": 4,
  "expected_block_length": 2,
  "draws": 1999,
  "seed": 70,
  "alpha_ppm": 50000,
  "fdr_ppm": 50000
}
```

The panel contains a `benchmark_scores` integer array and a `trial_scores`
object mapping each declared ID to an integer array. Export the same regular
chronological grid, scoring rule and exact scale for every column. Benchmark
scores must score the declared forecast (0.5 or `market_implied_probability`)
against the same observations. The command checks lengths and the trial
census. The export producer is responsible for alignment, lossless scaling,
benchmark provenance and avoiding future information. Retain the export and
plan alongside the original ledger. Previously inspected data is exploratory.

## Methods

- Bailey et al., [CSCV algorithm §2.2](https://citeseerx.ist.psu.edu/document?doi=b6356f7aaee697d0dd4fbebe1e9a1bcb8c99c371&repid=rep1&type=pdf).
  Use mean score as the selection statistic over equal chronological blocks.
  Evaluate all complementary half-block assignments, with 2 to 16 blocks.
  In-sample ties use the declared order and out-of-sample ties use midranks.
  The logit of rank divided by N + 1 is nonpositive exactly when the selected
  trial beats at most as many peers as beat it. The report counts those splits
  and records how often each ledger ID was selected.
- White, [Reality Check §3](https://bashtage.github.io/kevinsheppard.com/files/teaching/mfe/advanced-econometrics/White.pdf),
  and Politis–Romano, [Stationary Bootstrap §2](https://users.ssc.wisc.edu/~bhansen/718/Politis%20Romano.pdf).
  Subtract the benchmark score per period. Draw one common row path per
  replicate, restarting at a uniform index with probability 1 divided by the
  declared expected block length and otherwise advancing in circular order.
  Compare the observed maximum sum to the maximum centered resampled sum.
  The usual square-root sample-size scaling cancels because the samples have
  equal lengths. Count equal statistics in the upper tail and use
  (exceedances + 1) / (draws + 1) for the finite simulation.
- Romano–Wolf, [Basic StepM §3](https://econ-papers.upf.edu/papers/712.pdf).
  Use the unstudentized one-sided version. Order hypotheses by descending
  observed excess, compare each to the bootstrap maximum over its remaining
  subset, and take cumulative maxima of those tail probabilities to obtain
  monotone adjusted p-values.
- Benjamini–Hochberg, [§3.1](https://www.stat.cmu.edu/~ryantibs/journalclub/benjamini_1995.pdf).
  Find the largest sorted marginal p-value that meets rank × q / N. Flag
  that prefix. The original guarantee assumes independent null p-values.
  Shared markets can induce cross-trial dependence. Stepdown targets
  asymptotic familywise control under bootstrap validity assumptions.

Sums and comparisons use exact integers, with ratios reported as numerator
and denominator. No fields use floating point. The output is a research
diagnostic and has no strategy promotion or trading effect.

## Synthetic verification

The fixed 160-run regression uses four independent candidates with
serially dependent synthetic scores. Noise PBO was 506/960 (52.7%) and
planted-signal PBO was 1/960 (0.1%). At nominal 5%, the observed all-null
rejection rates were 15/160 for BH (9.4%) and 11/160 for stepdown (6.9%).
The regression bounds guard implementation drift. These observed rates are
above nominal, so the fixture does not establish nominal finite-sample
control. Calibration on archived real price paths remains open.
