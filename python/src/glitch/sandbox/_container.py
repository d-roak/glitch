"""One job per container start. The web service never launches this program."""

from __future__ import annotations

import ctypes
import json
import os
import select
import selectors
import shutil
import signal
import socket
import stat
import struct
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path
from time import monotonic, sleep
from types import FrameType

# The runner image copies only this package and the technique input types.
from ._protocol import HOUR_MS, MAX_BARS, MAX_INPUT, SOCKET_PATH, WALL_SECONDS, read_frame, write_frame


class JobTimeout(Exception):
    pass


class InvalidSignals(Exception):
    pass


def _evaluate(payload: bytes, count: int, check: Callable[[], None]) -> bytes:
    # The worker may write anywhere on this bounded tmpfs. Scrub between
    # cutoffs so a full run cannot leave data for its shorter replays.
    scratch = Path("/tmp")
    for path in scratch.iterdir():
        if path.is_dir() and not path.is_symlink():
            shutil.rmtree(path)
        else:
            path.unlink()
    with subprocess.Popen(
        [sys.executable, "-I", "-S", "-B", "/app/worker.py"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env={},
        cwd=scratch,
        close_fds=True,
    ) as process:
        try:
            output = _exchange(process, payload, count + 1, check)
        finally:
            if process.poll() is None:
                process.kill()
        if process.returncode != 0:
            raise InvalidSignals
    if len(output) != count + 1 or output[:1] != b"S" or any(value not in (0, 1, 255) for value in output[1:]):
        raise InvalidSignals
    return output


def _exchange(process: subprocess.Popen[bytes], payload: bytes, expected: int, check: Callable[[], None]) -> bytes:
    assert process.stdin is not None and process.stdout is not None
    stdin, stdout = process.stdin, process.stdout
    pending = memoryview(payload)
    output = bytearray()
    with selectors.DefaultSelector() as selector:
        for pipe, event in ((stdin, selectors.EVENT_WRITE), (stdout, selectors.EVENT_READ)):
            os.set_blocking(pipe.fileno(), False)
            selector.register(pipe, event)
        while selector.get_map() or process.poll() is None:
            check()
            for key, _ in selector.select(0.05):
                if key.fileobj is stdin:
                    try:
                        pending = pending[os.write(key.fd, pending[:65536]) :]
                    except BlockingIOError:
                        continue
                    except BrokenPipeError:
                        pending = pending[:0]
                    if not pending:
                        selector.unregister(stdin)
                        stdin.close()
                else:
                    chunk = os.read(key.fd, expected + 1 - len(output))
                    if not chunk:
                        selector.unregister(stdout)
                    output.extend(chunk)
                    if len(output) > expected:
                        raise InvalidSignals
    return bytes(output)


def _job(conn: socket.socket) -> None:
    deadline = monotonic() + WALL_SECONDS - 0.25

    def check_time() -> None:
        if monotonic() >= deadline:
            raise JobTimeout

    def check_worker() -> None:
        check_time()
        if select.select([conn], [], [], 0)[0]:
            raise EOFError("job lease closed")

    try:
        payload = read_frame(conn, MAX_INPUT, check_time)
        source, bars, funding, params = json.loads(payload)
        count = len(bars)
        if not 2 <= count <= MAX_BARS or len(funding) > MAX_BARS or len(source) > 65536:
            raise ValueError("job input exceeds its budget")
        output = _evaluate(payload, count, check_worker)
        for prefix in sorted({max(1, count // 4), count // 2, count * 3 // 4, count - 1}):
            end = bars[prefix - 1][0] + HOUR_MS
            subset = [source, bars[:prefix], [row for row in funding if row[0] < end], params]
            trial = _evaluate(json.dumps(subset, allow_nan=False).encode("ascii"), prefix, check_worker)
            for index, (actual, expected) in enumerate(zip(trial[1:], output[1 : prefix + 1], strict=True)):
                if actual != expected:
                    write_frame(conn, b"L" + struct.pack("!II", prefix, index), check_time)
                    return
    except JobTimeout:
        # Allow one short, bounded attempt to report the worker deadline.
        deadline += 0.1
        write_frame(conn, b"T", check_time)
        return
    except (InvalidSignals, ValueError, TypeError, IndexError, KeyError, RecursionError):
        output = b"E"
    write_frame(conn, output, check_time)


def _verify_runtime(cgroup: Path, interfaces: Path, queues: Path) -> None:
    for name, expected in {
        "memory.max": ("134217728",),
        "memory.swap.max": ("0",),
        "pids.max": ("16",),
        "cpu.max": ("100000", "100000"),
    }.items():
        if tuple((cgroup / name).read_text().split()) != expected:
            raise RuntimeError(f"Strategy runner requires the configured {name} limit")
    if {entry.name for entry in interfaces.iterdir()} != {"lo"}:
        raise RuntimeError("Strategy runner requires loopback-only networking")
    try:
        mount = queues.stat()
    except FileNotFoundError:
        return
    if not stat.S_ISDIR(mount.st_mode) or not os.statvfs(queues).f_flag & os.ST_RDONLY:
        raise RuntimeError("Strategy runner requires a read-only /dev/mqueue")


def _stop(signum: int, frame: FrameType | None) -> None:
    raise SystemExit(0)


def main() -> None:
    if os.getpid() != 1:
        raise RuntimeError("Strategy runner must be PID 1 in its private PID namespace")
    # Linux gives PID 1 special signal semantics. Handle Docker shutdown explicitly.
    signal.signal(signal.SIGTERM, _stop)
    signal.signal(signal.SIGINT, _stop)
    started = monotonic()
    _verify_runtime(Path("/sys/fs/cgroup"), Path("/sys/class/net"), Path("/dev/mqueue"))
    if any(Path("/tmp").iterdir()):
        raise RuntimeError("Strategy runner requires fresh scratch storage")
    # Workers run as the same non-root UID. Hide the trusted parent's memory
    # and descriptors, including the job socket, from /proc and ptrace.
    if ctypes.CDLL(None).prctl(4, 0, 0, 0, 0) != 0:  # PR_SET_DUMPABLE
        raise RuntimeError("Could not protect the runner supervisor")
    with socket.socket(socket.AF_UNIX) as conn:
        while True:
            try:
                conn.connect(SOCKET_PATH)
                break
            except (FileNotFoundError, ConnectionRefusedError):
                sleep(0.1)
        conn.setblocking(False)
        try:
            _job(conn)
        except (EOFError, OSError, JobTimeout):
            # A vanished or timed-out client drops this job's entire lifetime.
            pass
    # Docker resets restart backoff once a container has run for ten seconds.
    # No worker or job socket survives this wait.
    sleep(max(0, 10.1 - (monotonic() - started)))


if __name__ == "__main__":
    main()
