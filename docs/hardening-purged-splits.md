# Purged split planner performance

The planner now merges exclusions once per group. It walks the groups in
chronological order and advances a cursor through the compact intervals as
it considers sorted training labels. Split order, selected labels, embargo
boundaries and path construction stay byte-identical in the benchmark.

The [raw paired samples](hardening-baselines/offline-002-purged-splits.jsonl)
use the [baseline harness](https://github.com/glitch-trading/glitch-core/pull/347).
Both binaries ran on logical CPU 0 with the same compiler, release
flags and production source outside the planner. Three paired trials alternate
run order. Each figure is the median of the three per-invocation trial
medians. Every output digest matches the original baseline.

| Workload | Before ms | After ms | Measured factor |
| --- | ---: | ---: | ---: |
| canonical-json | 0.409 | 0.440 | 0.93× |
| decimal-rounding | 1.556 | 1.481 | 1.05× |
| hourly-replay | 9.334 | 8.804 | 1.06× |
| paper-fok | 1.188 | 1.087 | 1.09× |
| purged-splits | 25.875 | 5.547 | 4.66× |

Only the split planner changed. The other timings indicate run-to-run
variation. The measured improvement is below the 100× target.

The test suite compares generated sorted histories to a direct
closed-intersection/embargo oracle. The
[Z3 interval lemmas](../tools/hardening/proofs/purged_split_cursor.smt2)
verify the local cursor discard, earliest-start, overlap merge and
embargo-extension rules. All four applicability queries are satisfiable
and all four counterexample queries are unsatisfiable. They do not model
every implementation detail of the planner.

Callgrind recorded 22.97 billion instructions for the baseline and 6.63
billion for the optimized purged-split workload, a 3.46× reduction in the
profiled instruction count. Full `just verify` passed, including the
committed golden accounting vectors and installed-wheel tests.
