from __future__ import annotations

import argparse
import concurrent.futures
import gzip
import hashlib
import json
import multiprocessing
import os
import random
import resource
import subprocess
import sys
import threading
from collections.abc import Callable, Iterator
from decimal import Decimal
from multiprocessing.synchronize import Barrier
from pathlib import Path
from statistics import median
from time import perf_counter_ns, sleep

import bindings_spike as native
import numpy as np
import pyarrow as pa

BARS = 1_000_000
TICKS = 328_156
SAMPLES = 7
TICK_CHANNEL_COUNTS = {
    "bbo:BTC": 38127,
    "bbo:ETH": 38394,
    "bbo:HYPE": 32314,
    "bbo:SOL": 32970,
    "bbo:xyz:CL": 20776,
    "bbo:xyz:GOLD": 25142,
    "bbo:xyz:NVDA": 17435,
    "bbo:xyz:XYZ100": 24331,
    "l2Book:BTC": 6698,
    "l2Book:ETH": 6695,
    "l2Book:HYPE": 6693,
    "l2Book:SOL": 6695,
    "l2Book:xyz:CL": 6690,
    "l2Book:xyz:GOLD": 6691,
    "l2Book:xyz:NVDA": 6687,
    "l2Book:xyz:XYZ100": 6688,
    "trades:BTC": 13456,
    "trades:ETH": 9420,
    "trades:HYPE": 9588,
    "trades:SOL": 5147,
    "trades:xyz:CL": 2350,
    "trades:xyz:GOLD": 2012,
    "trades:xyz:NVDA": 762,
    "trades:xyz:XYZ100": 2139,
}


def timed[T](function: Callable[[], T], samples: int = SAMPLES) -> tuple[T, list[int]]:
    times = []
    for _ in range(samples):
        started = perf_counter_ns()
        result = function()
        times.append(perf_counter_ns() - started)
    return result, times


def bars() -> pa.RecordBatch:
    rng = np.random.default_rng(160)
    columns = [pa.array(rng.integers(10_000, 20_000, size=BARS)) for _ in range(2)]
    return pa.record_batch(columns, names=["left", "right"])


def synthetic_records() -> Iterator[bytes]:
    counts = TICK_CHANNEL_COUNTS
    channels = [key for key, count in counts.items() for _ in range(count)]
    channels.extend(["control"] * (TICKS - len(channels)))
    rng = random.Random(160)
    rng.shuffle(channels)
    for index, key in enumerate(channels):
        channel, _, coin = key.partition(":")
        received = 1_800_000_000_000 + index + index // 17
        price = rng.randrange(10_000, 20_000)
        bid = {"px": str(price), "sz": "0.025", "n": 1}
        ask = {"px": str(price + 1), "sz": "0.030", "n": 2}
        data = {"coin": coin, "time": received}
        if channel == "l2Book":
            data.update(fast=True, levels=[[bid] * 5, [ask] * 5])
        elif channel == "bbo":
            data["bbo"] = [bid, ask]
        payload = {"channel": channel, "data": data}
        if channel == "trades":
            payload["data"] = [
                {**data, "px": str(price), "sz": "0.025", "side": "B", "tid": index, "hash": "0x" + "0" * 64}
            ]
        yield json.dumps(
            {
                "kind": "connected" if channel == "control" else "message",
                "received_ms": received,
                "monotonic_ns": index * 1_000_000,
                "connection": 1,
                "payload": {} if channel == "control" else payload,
            },
            separators=(",", ":"),
        ).encode()


def archive_records(archive: Path) -> Iterator[bytes]:
    for path in sorted(archive.glob("events-*.jsonl.gz")):
        with gzip.open(path, "rb") as stream:
            yield from stream


def ticks(archive: Path | None) -> pa.RecordBatch:
    left, right = [], []
    for line in synthetic_records() if archive is None else archive_records(archive):
        record = json.loads(line)
        left.append(record["received_ms"])
        right.append(record["monotonic_ns"] // 1_000_000)
    if len(left) != TICKS:
        raise ValueError(f"Expected {TICKS} envelopes, got {len(left)}")
    return pa.record_batch([pa.array(left), pa.array(right)], names=["left", "right"])


def strategy(batch: pa.RecordBatch) -> pa.Array:
    left, right = (column.to_numpy(zero_copy_only=True) for column in batch.columns)
    return pa.array((left % 3 - right % 3).clip(-1, 1).astype(np.int8))


def on_bar(view: tuple[int, int]) -> int:
    left, right = view
    difference = left % 3 - right % 3
    return (difference > 0) - (difference < 0)


def address(values: pa.Array) -> int:
    return values.buffers()[1].address


def raw(values: object) -> bytes:
    return memoryview(pa.array(values).buffers()[1]).tobytes()


def vector(batch: pa.RecordBatch) -> tuple[object, int, int]:
    return native.vector(batch, strategy(batch))


def guard(batch: pa.RecordBatch, signals: pa.Array, count: int) -> None:
    for index in np.linspace(0, len(batch) - 2, count, dtype=int):
        prefix = strategy(batch.slice(0, int(index) + 1))
        if not prefix.equals(signals.slice(0, len(prefix))):
            raise AssertionError(f"Prefix mismatch at {index}")


def bounded_probe(batch: pa.RecordBatch) -> dict[str, object]:
    assert native.input_addresses(batch) == tuple(address(column) for column in batch.columns)
    assert native.input_addresses(batch.slice(1)) == tuple(address(column) + 8 for column in batch.columns)
    research = np.arange(len(batch), dtype=np.float64)
    assert native.numpy_address(research) == research.ctypes.data
    signals, strategy_ns = timed(lambda: strategy(batch))
    imported_signal = pa.array(signals)
    output, rust_address, _ = native.vector(batch, imported_signal)
    assert address(pa.array(output)) == rust_address
    native_kernel, callback_gil_ns = [], []

    def measure_vector() -> object:
        result, _, kernel_ns = native.vector(batch, signals)
        native_kernel.append(kernel_ns)
        return result

    def measure_callback() -> object:
        result, gil_ns = native.callback(batch, on_bar)
        callback_gil_ns.append(gil_ns)
        return result

    vector_result, native_call_ns = timed(measure_vector)
    boundary_ns = [whole - kernel for whole, kernel in zip(native_call_ns, native_kernel, strict=True)]
    _, end_to_end_ns = timed(lambda: vector(batch))
    callback_result, callback_ns = timed(measure_callback)
    assert raw(vector_result) == raw(callback_result)
    guard_ns = {str(count): timed(lambda count=count: guard(batch, signals, count), 3)[1] for count in (1, 8, 32)}
    try:
        leaky = np.roll(signals.to_numpy(), -1)
        leaky[-1] = 2
        guard(batch, pa.array(leaky), 8)
    except AssertionError:
        pass
    else:
        raise AssertionError("Guard accepted an inconsistent prefix")

    return {
        "rows": len(batch),
        "sha256": hashlib.sha256(raw(vector_result)).hexdigest(),
        "strategy_ns": strategy_ns,
        "vector_e2e_ns": end_to_end_ns,
        "vector_native_call_ns": native_call_ns,
        "vector_kernel_ns": native_kernel,
        "vector_residual_ns": boundary_ns,
        "vector_residual_share_of_call": median(boundary_ns) / median(native_call_ns),
        "vector_residual_share_of_e2e": median(boundary_ns) / median(end_to_end_ns),
        "callback_total_ns": callback_ns,
        "callback_gil_held_ns": callback_gil_ns,
        "callback_gil_held_ns_per_row": median(callback_gil_ns) / len(batch),
        "prefix_guard_ns": guard_ns,
    }


worker_barrier: Barrier


def init_worker(barrier: Barrier) -> None:
    global worker_barrier
    worker_barrier = barrier


def shard(batch: pa.RecordBatch) -> tuple[int, bytes, bytes]:
    worker_barrier.wait(timeout=60)
    return os.getpid(), raw(vector(batch)[0]), raw(native.callback(batch, on_bar)[0])


def pool_results(workers: int, archive: Path | None) -> dict[str, str]:
    results = {}
    context = multiprocessing.get_context("spawn")
    with concurrent.futures.ProcessPoolExecutor(
        max_workers=workers,
        mp_context=context,
        initializer=init_worker,
        initargs=(context.Barrier(workers),),
    ) as pool:
        for name, batch in (("bars", bars()), ("ticks", ticks(archive))):
            boundaries = [len(batch) * n // workers for n in range(workers + 1)]
            parts = (batch.slice(start, end - start) for start, end in zip(boundaries, boundaries[1:], strict=False))
            pids, vector_parts, callback_parts = zip(*pool.map(shard, parts), strict=True)
            assert len(set(pids)) == workers
            vector_bytes, callback_bytes = b"".join(vector_parts), b"".join(callback_parts)
            assert vector_bytes == callback_bytes == raw(vector(batch)[0])
            results[name] = hashlib.sha256(vector_bytes).hexdigest()
    return results


def gil_probe(detached: bool) -> int:
    ready, sample, done = threading.Event(), threading.Event(), threading.Event()
    count = 0

    def observer() -> None:
        nonlocal count
        ready.set()
        sample.wait()
        while not done.is_set():
            count += 1
            sleep(0.001)

    thread = threading.Thread(target=observer)
    thread.start()
    ready.wait()
    previous = sys.getswitchinterval()
    sys.setswitchinterval(5)
    try:
        sample.set()
        native.progress_probe(detached, 120)
        done.set()
    finally:
        sys.setswitchinterval(previous)
        thread.join()
    return count


def decimal_probe() -> dict[str, object]:
    rng = random.Random(160)
    values = []
    for index in range(BARS):
        digits = index % 28 + 1
        coefficient = rng.randrange(10 ** (digits - 1), 10**digits)
        values.append(Decimal(coefficient if index % 2 else -coefficient).scaleb(-12))
    values.extend([Decimal("0.000000000000"), Decimal("9999999999999999.999999999999")])
    texts, format_ns = timed(lambda: [format(value, "f") for value in values], 3)
    result, strings_ns = timed(lambda: native.decimal_strings(texts), 3)
    assert result == texts
    decoded, parse_ns = timed(lambda: [Decimal(text) for text in result], 3)
    assert all(original.as_tuple() == other.as_tuple() for original, other in zip(values, decoded, strict=True))
    source, make_arrow_ns = timed(lambda: pa.array(values, type=pa.decimal128(28, 12)), 3)
    (exported, rust_address), arrow_ns = timed(lambda: native.decimal_arrow(source))
    output = pa.array(exported)
    assert address(source) == rust_address == address(output)
    decoded, decode_arrow_ns = timed(output.to_pylist, 3)
    assert all(original.as_tuple() == other.as_tuple() for original, other in zip(values, decoded, strict=True))
    return {
        "random_values": BARS,
        "edge_values": len(values) - BARS,
        "scale": 12,
        "python_format_ns": format_ns,
        "strings_round_trip_ns": strings_ns,
        "python_parse_ns": parse_ns,
        "python_to_arrow_ns": make_arrow_ns,
        "arrow_round_trip_ns": arrow_ns,
        "arrow_to_python_ns": decode_arrow_ns,
    }


def verify_errors(batch: pa.RecordBatch) -> None:
    checks = [
        (lambda: native.vector(batch, pa.array([0], type=pa.int8())), "SIGNAL_LENGTH"),
        (lambda: native.vector(batch, pa.array([0], type=pa.int16())), "SIGNAL_TYPE"),
        (lambda: native.vector(batch.slice(0, 1), pa.array([2], type=pa.int8())), "SIGNAL_VALUE"),
        (lambda: native.decimal_strings(["1.00"]), "DECIMAL_STRING"),
        (lambda: native.decimal_arrow(pa.array([1])), "DECIMAL_TYPE"),
    ]
    for function, expected in checks:
        try:
            function()
        except native.InputError as error:
            assert isinstance(error, native.EngineError) and error.args == (expected,)
        else:
            raise AssertionError(f"Expected {expected}")


def panic_probe(abort: bool) -> dict[str, object]:
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    code = "import bindings_spike as n; n.panic_probe(True, True, 1)"
    if not abort:
        code = (
            "import bindings_spike as n\n"
            "try: n.panic_probe(True, True, 1)\n"
            "except n.InternalError as e: assert isinstance(e, n.EngineError) and e.args == ('ENGINE_PANIC',)\n"
            "else: raise AssertionError('missing panic')"
        )
    child = subprocess.run([sys.executable, "-c", code], capture_output=True, check=False)
    assert child.returncode == (-6 if abort else 0), child.stderr
    caught = timed(lambda: native.panic_probe(True, False, BARS))[1]
    direct = timed(lambda: native.panic_probe(False, False, BARS))[1]
    return {"trigger_returncode": child.returncode, "rounds": BARS, "catch_ns": caught, "direct_ns": direct}


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Offline benchmark. Run in the standalone project after dependency setup."
    )
    parser.add_argument("--archive", type=lambda path: Path(path).resolve())
    parser.add_argument("--workers", type=int, choices=(1, 2, 8))
    parser.add_argument("--abort-panic-only", action="store_true")
    args = parser.parse_args()
    if args.abort_panic_only:
        print(json.dumps(panic_probe(abort=True), indent=2))
        return
    if args.workers is not None:
        print(json.dumps(pool_results(args.workers, args.archive)))
        return

    candle_batch = bars()
    verify_errors(candle_batch)
    candle_data = bounded_probe(candle_batch)
    del candle_batch
    tick_batch, projection_ns = timed(lambda: ticks(args.archive), 3)
    tick_data = bounded_probe(tick_batch)
    del tick_batch
    parity = {}
    expected = {"bars": candle_data["sha256"], "ticks": tick_data["sha256"]}
    for seed in (0, 7, 160):
        for workers in (1, 2, 8):
            command = [sys.executable, __file__, "--workers", str(workers)]
            if args.archive is not None:
                command.extend(["--archive", str(args.archive)])
            output = subprocess.check_output(command, env={**os.environ, "PYTHONHASHSEED": str(seed)})
            parity[f"{seed}/{workers}"] = json.loads(output)
            assert parity[f"{seed}/{workers}"] == expected
    progress = {"attached": gil_probe(False), "detached": gil_probe(True)}
    assert progress["attached"] == 0 < progress["detached"], progress
    print(
        json.dumps(
            {
                "bars": candle_data,
                "ticks": tick_data,
                "tick_source": "synthetic envelopes" if args.archive is None else "local archive",
                "tick_projection_ns": projection_ns,
                "gil_observer_iterations": progress,
                "panic": panic_probe(abort=False),
                "decimal": decimal_probe(),
                "parity_sha256": parity,
            },
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
