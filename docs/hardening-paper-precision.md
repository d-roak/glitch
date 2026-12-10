# Paper FOK precision-check performance

Callgrind attributed 28.46% of paper FOK preparation instructions to
decimal remainder and 24.69% to positive decimal validation, inclusive
of their callees. Preparation now reuses the fixed decimal constants
instead of converting them on every call. It checks share and notional
alignment by quantizing to the required scale and comparing with the
original value. Market price tick validation still uses exact remainder
for arbitrary tick sizes.

The regression test compares both alignment checks at the two fixed
scales across coefficients and exponents. The existing paper parity
suite checks fee reserve and cash-cap boundaries.

[Raw paired samples](hardening-baselines/offline-004-paper-precision.jsonl)
use the [baseline harness](https://github.com/glitch-trading/glitch-core/pull/347).
Both release binaries ran pinned to logical CPU 0 with matching compiler
and release flags. Each figure is the median of three alternating trials
using per-invocation trial medians. All five output digests match the
original baseline.

| Workload | Before ms | After ms | Measured factor |
| --- | ---: | ---: | ---: |
| canonical-json | 0.424 | 0.403 | 1.05× |
| decimal-rounding | 1.498 | 1.489 | 1.01× |
| hourly-replay | 9.404 | 9.629 | 0.98× |
| paper-fok | 1.069 | 0.764 | 1.40× |
| purged-splits | 25.867 | 26.009 | 0.99× |

Paper FOK exercises the optimized path. The other rows show the observed
variation in unchanged workloads. The measured gain is below 100×.

Callgrind recorded 4.17 billion instructions before and 2.87 billion
after for paper FOK preparation.
