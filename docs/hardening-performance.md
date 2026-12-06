# Offline performance baselines

The [benchmark executable](../crates/glitch-parity/examples/offline_bench.rs)
runs deterministic local workloads. It lives in the standalone parity
workspace so benchmarking paper order preparation does not add an execution
dependency to research crates. It receives no exchange configuration.

## Baseline 001

- Production source revision: `77e6796f9f308d82902152dd379a7f32f9e6e50f`.
- Host: x86-64 AMD EPYC-Genoa, Linux, four available logical CPUs. Measurements were pinned to logical CPU 0.
- Compiler: rustc 1.100.1, LLVM 23.1.5. Release optimization, abort-on-panic, and overflow checks match the workspace release profile.
- Method: one warm-up and nine timed batches for each workload. Reported milliseconds are the median batch duration divided by the number of invocations. Fixture construction, Cargo build time and output hashing are outside the timed interval. Each result includes a SHA-256 digest of its deterministic output.

[Raw timing samples and output hashes](hardening-baselines/offline-001.jsonl)

| Workload | One invocation | Median ms | Observed range ms |
| --- | --- | ---: | ---: |
| Canonical JSON | Strict decoding and canonical encoding of the committed golden data fixture. | 0.912 | 0.395–1.640 |
| Decimal rounding | Parse and round exact products for 4,096 decimal inputs. | 3.312 | 2.081–4.111 |
| Hourly replay | 2,400 synthetic hourly bars with fixed fees, slippage, funding, and direction changes. | 22.639 | 19.457–29.967 |
| Paper FOK | Prepare 512 synthetic orders against a two-sided book. | 3.083 | 2.007–4.202 |
| Purged splits | Plan walk-forward and combinatorial splits for 24,000 label intervals across eight groups. | 54.698 | 35.026–74.384 |

The timing ranges reflect shared-host variation. Treat optimization figures
as workload measurements from paired reruns, rather than extrapolating them
to all strategies or hardware. External collection, real order submission,
and datasets absent from the checkout are outside this baseline.

```sh
CARGO_PROFILE_RELEASE_PANIC=abort CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true \
  cargo build --locked --offline --release --manifest-path crates/glitch-parity/Cargo.toml --example offline_bench
taskset -c 0 crates/glitch-parity/target/release/examples/offline_bench
```

Pass a workload name to the executable to run it independently. Performance
changes need to preserve the output digests and pass the existing offline
golden/parity checks. A digest match on these fixtures covers these fixtures.

## Split planner profile

The kernel denied hardware performance event access. An instruction profile
using Callgrind 3.22.0 attributed 98.33% of baseline purged-split instructions
to the split builder including its callees. Training-row filtering accounted
for 74.15% inclusive, while the top-level interval sort accounted for 16.47%
inclusive. These are instructions, not wall-clock percentages, and inclusive
counts may overlap.

```sh
valgrind --tool=callgrind --callgrind-out-file=split.callgrind \
  crates/glitch-parity/target/release/examples/offline_bench purged-splits
callgrind_annotate --inclusive=yes split.callgrind
```
