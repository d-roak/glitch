import os
import socket
import struct
import subprocess
import sys
from time import monotonic

import pytest
from glitch.sandbox._container import InvalidSignals, _exchange, _job
from glitch.sandbox._protocol import read_frame


def test_job_rejects_malformed_input_without_running_worker() -> None:
    client, runner = socket.socketpair()

    def check() -> None:
        assert monotonic() < deadline

    with client, runner:
        body = b'["draft", [], [], null]'
        os.write(client.fileno(), struct.pack("!I", len(body)) + body)
        _job(runner)
        deadline = monotonic() + 1
        assert read_frame(client, 1, check) == b"E"


def test_exchange_rejects_extra_worker_bytes() -> None:
    deadline = monotonic() + 2

    def check() -> None:
        assert monotonic() < deadline, "timed out draining worker output"

    with subprocess.Popen(
        [sys.executable, "-I", "-c", "import os; os.read(0, 1); os.write(1, b'123')"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    ) as worker:
        with pytest.raises(InvalidSignals):
            _exchange(worker, b"input", 2, check)
