# Canonical JSON key-check performance

Callgrind attributed 69.47% of baseline canonical JSON instructions to
strict decoding and 23.85% to JCS encoding, inclusive of their callees.
The decoder now checks for duplicate keys directly in the first eight
entries. Larger objects still use a hash set. Sorted encoding checks
adjacent keys after sorting, before encoding children. JCS uses byte
ordering for ASCII-only keys and UTF-16 ordering for mixed Unicode keys.
Python encoding with sorting disabled keeps insertion order.

The tests cover aliases across the decoder's hash-set boundary and duplicate
error precedence in each encoding mode. Existing Unicode ordering tests and
frozen provenance digests exercise the serialized bytes.

[Raw paired samples](hardening-baselines/offline-005-canonical-json.jsonl)
use the [baseline harness](https://github.com/glitch-trading/glitch-core/pull/347).
Both release binaries ran pinned to logical CPU 0 with matching compiler
and release flags. Each figure is the median of three alternating trials
using per-invocation trial medians. All five output digests match the
original baseline.

| Workload | Before ms | After ms | Measured factor |
| --- | ---: | ---: | ---: |
| canonical-json | 0.400 | 0.332 | 1.21× |
| decimal-rounding | 1.368 | 1.679 | 0.82× |
| hourly-replay | 8.784 | 9.391 | 0.94× |
| paper-fok | 1.137 | 1.135 | 1.00× |
| purged-splits | 26.338 | 28.200 | 0.93× |

The four control workloads do not call the changed decoder or encoder in
their timed operations. Their measured variation reflects a shared runner
that also ran the paper verification suite. The canonical JSON gain is below
100×.

Callgrind recorded 1.62 billion instructions before and 1.30 billion
after for canonical JSON.
