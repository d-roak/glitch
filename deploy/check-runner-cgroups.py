"""Trusted CI probe, run in a separate container with the runner's cgroups."""

import errno
import signal
import subprocess
import sys
from pathlib import Path


def oom_kills() -> int:
    events = Path("/sys/fs/cgroup/memory.events").read_text()
    return int(dict(line.split() for line in events.splitlines())["oom_kill"])


before = oom_kills()
hog = subprocess.run([sys.executable, "-c", "bytearray(192 * 1024 * 1024)"], timeout=8, check=False)
assert hog.returncode == -signal.SIGKILL and oom_kills() == before + 1, hog

children = []
try:
    for _ in range(16):
        try:
            children.append(subprocess.Popen([sys.executable, "-c", "import time; time.sleep(20)"]))
        except OSError as error:
            assert error.errno == errno.EAGAIN, error
            assert len(children) == 15, children
            break
    else:
        raise AssertionError("runner cgroup allowed more than 16 processes")
finally:
    for child in children:
        child.kill()
    for child in children:
        child.wait()
