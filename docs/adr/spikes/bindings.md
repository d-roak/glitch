# Python–Rust bindings spike

Issue [#160](https://github.com/glitch-trading/glitch-core/issues/160) · baseline `c707bbf` · evidence for [#161](https://github.com/glitch-trading/glitch-core/issues/161) and the [#179 strategy API](https://github.com/glitch-trading/glitch-core/issues/179).

## Recommendation

Make the Arrow batch interface with signed `int8` signals the default for #179. Give strategies explicitly as-of feature columns, validate signal length, nulls and domain before using the output, and keep deterministic simulation and accounting in Rust. Keep per-bar callbacks for reference strategies and sequential rules whose state cannot readily be expressed as a batch. Callbacks receive immutable scalar views. The default recommendation concerns the transport and execution model. Feature construction and Rust's event ordering still have to enforce time availability.

In research validation, rerun selected prefixes with fresh strategy state and compare the entire overlapping output. Freeze prefix selection along with the study configuration. Sampled checks can miss leaks, and the measured implementation assumes the strategy can be called from scratch. Use direct tests for as-of feature joins, next-bar fills and declaration cutoffs. The row-local stub can split arbitrary process shards. Stateful production replay will need separate checks of warmup, handoff and partition boundaries.

Use decimal128 for homogeneous fixed-scale columns where precision and scale are explicit. Use a canonical string path when the data needs more general decimal representations. The spike's Rust string sample uses a checked signed `i128` at scale 12 to compare both methods over the same domain. It covers one million random signed coefficients of one to 28 digits plus zero and the positive upper bound. Exponents outside that fixed domain, signed zero, arbitrary scales and rounding policy remain design work. The probe compares Python decimal tuples, including scale, and does no monetary arithmetic.

| Alternative | Decision |
| --- | --- |
| Per-bar Python as the default | Reserve it for sequential or reference strategies. Every step pays for Python argument construction, dispatch and result extraction while attached. Captured state can still contain future data. |
| NumPy as the universal transport | Use its contiguous float views for research columns only. Arrow also carries typed nullable columns and fixed-scale decimals. A NumPy read-only borrow does not freeze other aliases, so the probe stays attached. |
| Canonical strings for every money column | Reserve strings for text-facing or variable-scale boundaries. Boxing, UTF-8 conversion and parsing add work per cell. |
| Panic abort for the Python extension by default | Prefer checked errors and an explicit unwind catch at the engine boundary. An abort terminates the worker and any unrelated Python work in it. The catch probe covers a deliberate unwind in a pure Rust kernel. |
| Free-threaded CPython as a prerequisite | Use regular CPython 3.12–3.14. A 3.14t rollout would require free-threaded wheel packaging, dependency compatibility, explicit aliasing and thread-safety review, and concurrent replay and ownership tests. This module declares GIL use. |

## Workloads and measurement

The [standalone project](../../../tools/spikes/bindings) uses PyO3 0.30.1, pyo3-arrow 0.21.0, rust-numpy 0.30.0, arro3-core 0.9.1, PyArrow 24.0.0, NumPy 2.4.4 and maturin 1.16.0. Cargo and Python dependencies are separately locked. The wheel under test is local Linux x86-64. The main project excludes the spike from Ruff discovery and its wheel includes only `quant`. Its source distribution excludes the spike's generated Cargo target directory. The spike imports no execution or market client modules.

- **Bars:** one million synthetic rows with two signed `int64` columns. Python runs a vectorized modulo and sign rule. Rust computes sign agreement as a simulation stub. No exchange prices, costs or fill behavior are modeled.
- **Ticks:** 328,156 synthetic NDJSON envelopes derived from the archived [recording counts](../../experiments/ticks-001-provenance.json), with BBO, five-level snapshots, trade envelopes and control rows. The timed boundary receives two projected timestamp columns, one row per envelope. JSON decoding and column construction are timed separately. The original gzip chunks were unavailable in this workspace. The same probe can consume them from an explicit local directory, but payload normalization and clock or event-quality checks are outside the projection.
- **Boundary residual:** each vector call measures the detached kernel internally and subtracts it from the whole extension-call time. The residual includes capsule import/export, validation, detach/reattach and Python call and timer overhead. It is an estimate, with the Python strategy time measured separately. No inference about production simulation speed follows from the stub.
- **Copies:** compare Rust input addresses with PyArrow values-buffer addresses, including an offset slice, and a Rust-created output's address with the reimported PyArrow buffer. This checks data-buffer aliasing. Rust still allocates the result, and the Python strategy allocates intermediate arrays. The result exports via arro3, so the engine path can use Arrow with no PyArrow runtime dependency.
- **Callback:** the attached span covers per-row tuple creation, Python dispatch and signal extraction. It is elapsed time spent in the attached phase, an estimate of GIL occupancy for this pure-Python callback. Interpreter handoffs or scheduler delays can occur within that span. The simulator then detaches just as for batches.
- **Reproducibility:** fixed seeds, static contiguous partitions and spawn pools. A per-batch barrier ensures the requested number of distinct worker processes participate. Compare exact ordered bytes for both paths with the serial vector output before hashing. Test seeds 0, 7 and 160 with 1, 2 and 8 workers each.
- **Errors:** `InputError` and `InternalError` derive from `EngineError` and expose stable codes through `args[0]`. Python callback exceptions and conversion errors at the FFI perimeter are outside the Rust-domain error mapping. Deliberate panics run in subprocesses. The steady-state measurements compare an explicit `catch_unwind` with a direct call under each compiler profile, with a non-inlined kernel and no intentional panic in the timed loop.

## Reproduce

Run from the repository root. Setup fetches public dependencies and Python runtimes. Benchmark and smoke execution uses local inputs.

```bash
cd tools/spikes/bindings
cargo fetch --locked
uv python install 3.13 3.14
uv sync --locked --no-install-project --python 3.12
uvx --from maturin==1.16.0 maturin --version

export CARGO_BUILD_JOBS=4
export CARGO_TARGET_DIR="$(mktemp -d /tmp/glitch-160-build.XXXXXX)"
mkdir -p dist
/usr/bin/time -f 'cold_seconds=%e' -o dist/build-timings.txt uv build --wheel --python 3.12
/usr/bin/time -f 'cached_seconds=%e' -a -o dist/build-timings.txt uv build --offline --wheel --python 3.12
/usr/bin/time -f 'editable_seconds=%e' -a -o dist/build-timings.txt uv sync --offline --locked --python 3.12
uv run --offline --no-sync python probe.py > dist/results.json

CARGO_BUILD_JOBS=3 cargo build --offline --locked --profile abort
mkdir -p dist/abort
ln -sf "$CARGO_TARGET_DIR/abort/libbindings_spike.so" dist/abort/bindings_spike.abi3.so
PYTHONPATH="$PWD/dist/abort" .venv/bin/python probe.py --abort-panic-only > dist/panic-abort.json

# Constant callback to estimate dispatch and argument-conversion cost.
.venv/bin/python - <<'PY' > dist/callback-constant.json
import json
from probe import bars, native, ticks

def constant(_view):
    return 0

samples = {}
for name, batch in (("bars", bars()), ("ticks", ticks(None))):
    samples[name] = [native.callback(batch, constant)[1] for _ in range(7)]
print(json.dumps(samples, indent=2))
PY

# Optional replay when the original verified local archive is available.
uv run --offline --no-sync python probe.py --archive /path/to/ticks-001
```

For the wheel smoke test, install the same wheel into each clean environment. Package installation can resolve Arro3 from PyPI. The smoke itself uses local arrays and PyArrow is absent.

```bash
wheel="$(realpath dist/glitch_bindings_spike-0.1.0-cp312-abi3-linux_x86_64.whl)"
scratch="$(mktemp -d /tmp/glitch-160-wheel.XXXXXX)"
sha256sum "$wheel"
stat -c '%s bytes' "$wheel"
for version in 3.12 3.13 3.14; do
  uv venv --offline --python "$version" "$scratch/$version"
  uv pip install --python "$scratch/$version/bin/python" "$wheel" arro3-core==0.9.1
  "$scratch/$version/bin/python" -I - <<'PY'
from importlib.util import find_spec
from platform import python_version

from arro3.core import Array, DataType, RecordBatch

import bindings_spike

assert find_spec("pyarrow") is None
batch = RecordBatch.from_arrays(
    [Array([2, 1], DataType.int64()), Array([1, 2], DataType.int64())],
    names=["left", "right"],
)
result, _, _ = bindings_spike.vector(batch, Array([1, 1], DataType.int8()))
assert result.to_pylist() == [1, -1]
print(python_version(), "Arro3-only wheel smoke passed")
PY
done
```

## Results

Measured on a KVM guest with four x86-64 AMD EPYC Genoa vCPUs, 7.6 GiB RAM, Linux 6.8.0-151-generic and glibc 2.39. Benchmarks used CPython 3.12.3, rustc 1.100.1 in release mode, and uv 0.13.10. [Raw timing samples and digests](../../../tools/spikes/bindings/results.json) are committed with the harness. Times here are medians, with seven repeats for boundary and callback measurements and three for projection and prefix checks. The measurements describe one machine and one rule.

| Measurement | 1M bars | 328k synthetic tick envelopes |
| --- | ---: | ---: |
| Vectorized end-to-end | 29.20 ms | 1.916 ms |
| Python signal generation | 22.88 ms | 1.612 ms |
| Rust extension call | 7.75 ms | 0.386 ms |
| Boundary residual | 0.104 ms | 0.012 ms |
| Residual / extension call | 1.35% | 3.19% |
| Residual / end-to-end | 0.36% | 0.64% |
| Callback total | 142.32 ms | 43.43 ms |
| Callback attached phase per decision | 138 ns | 131 ns |
| Constant callback attached phase per decision | 78 ns | 78 ns |
| Prefix rerun, 1 sample at first row | 0.095 ms | 0.037 ms |
| Prefix reruns, 8 evenly spaced samples | 41.78 ms | 6.43 ms |
| Prefix reruns, 32 evenly spaced samples | 118.45 ms | 26.04 ms |

The stub completed about 4.9× faster on bars and 22.7× faster on the tick projection with the vectorized interface. Synthetic envelope generation, JSON decoding and column construction together took 3.49 s before either boundary path. Eight sampled prefix reruns cost another 1.43× one full bar vector call or 3.36× one tick vector call. That cost will vary with strategy complexity and the chosen cutoffs.

- **Data ownership:** both Arrow input column addresses, their sliced offsets, the Rust result and the decimal128 values buffer matched at their respective boundaries. The NumPy research view also reported the original contiguous `float64` pointer.
- **Determinism:** exact vector and callback bytes matched the serial vector bytes in all nine seed × worker combinations on both workloads.
- **GIL:** the second Python thread advanced 109 times while the detached 120 ms CPU kernel ran and zero times during the attached control. The vector simulator uses the same `Python::detach` mechanism.
- **Decimal:** 1,000,002 exact round trips through each path. The Python canonical format step took 247.58 ms, the Rust string round trip took 491.55 ms including both boundary crossings, and Python parsed the results in 246.48 ms. For existing decimal128 buffers, the round trip took 6.33 µs. Creating the Arrow column from Python decimals took 239.73 ms and materializing Python decimals from the returned array took 905.41 ms. Keep decimal columns columnar for the transfer advantage.
- **Wheel:** 67.43 s cold with an empty Rust target and pre-fetched dependencies, 0.67 s cached, and 0.59 s editable sync reusing the Rust target. The `cp312-abi3-linux_x86_64` wheel was 3,460,874 bytes (SHA-256 `e542881d2ae76acbd4f582ba246c2ea897d34a8acfd4a159a68216783fc654cc`). The identical file passed the Arro3-only smoke test on CPython 3.12.3, 3.13.18 and 3.14.10.
- **Panics:** the unwind profile converted a deliberate panic to `InternalError('ENGINE_PANIC')`. The abort profile terminated the child with SIGABRT. The successful-path catch/direct medians over one million Rust calls were 2.00/1.94 ms under unwind and 1.40/1.42 ms under abort. The within-profile differences were small relative to sample variation. Compiler profile effects and machine noise limit cross-profile interpretation.
