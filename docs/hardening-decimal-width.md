# Exact decimal width conversion performance

Callgrind attributed 74.80% of inclusive hourly replay instructions to
`Dec::mul_round`. Widening through decimal text and quantizing the wide
result accounted for 24.35% and 42.31%, respectively.

The conversion now uses the decimal context's width cast for nonzero
finite values. It retains exact-conversion checks, and zero still uses
the text path because the native cast can change its sign. The regression
test compares canonical text and errors against the former text round trip
at both widths, including exponent and precision limits.

[Raw paired samples](hardening-baselines/offline-003-decimal-width.jsonl)
use the [baseline harness](https://github.com/glitch-trading/glitch-core/pull/347).
Both release binaries ran pinned to logical CPU 0 with the same compiler
and release flags. Each figure is the median of three alternating trials
using per-invocation trial medians. All five output digests match the
original baseline.

| Workload | Before ms | After ms | Measured factor |
| --- | ---: | ---: | ---: |
| canonical-json | 0.457 | 0.411 | 1.11× |
| decimal-rounding | 1.504 | 1.208 | 1.24× |
| hourly-replay | 9.797 | 5.399 | 1.81× |
| paper-fok | 1.186 | 1.198 | 0.99× |
| purged-splits | 27.266 | 25.227 | 1.08× |

Decimal rounding and hourly replay exercise the changed conversion.
The other rows show the observed variation in unaffected workloads.
These gains are below the 100× target.

Callgrind recorded 8.57 billion instructions before and 4.47 billion
after for hourly replay. Full `just verify` passed, including the million
CPython decimal vectors, committed golden accounting vectors and wheel
verification.
