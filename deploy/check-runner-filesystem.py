"""Verify Landlock denies writes even when a test-only mount grants them."""

import json
import os
import subprocess
import sys
from pathlib import Path

probe = Path("/landlock-probe")
assert os.access(probe, os.W_OK)
source = """
from array import array
import errno

class Strategy:
    def signal(self, batch, params):
        try:
            open("/landlock-probe/marker", "x")
        except OSError as error:
            assert error.errno == errno.EACCES
        else:
            raise AssertionError("Landlock allowed a write outside scratch")
        with open("/tmp/landlock-marker", "x") as stream:
            stream.write("scratch")
        return array("b", [0])
"""
payload = [source, [[0, "100", "100", "100", "100"]], [], None]
worker = subprocess.run(
    [sys.executable, "-I", "-S", "-B", "/app/worker.py"],
    input=json.dumps(payload).encode(),
    stdout=subprocess.PIPE,
    env={},
    timeout=5,
    check=True,
)
assert worker.stdout == b"S\x00"
assert not list(probe.iterdir())
assert Path("/tmp/landlock-marker").read_text() == "scratch"
