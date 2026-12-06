"""Replay the retired API's health command against generated loopback responses."""

import os
import re
import subprocess
import tarfile
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, HTTPServer
from io import BytesIO
from pathlib import Path
from queue import Queue
from threading import Thread

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

FIX = "3d69014ea391cc911c51b81ebf956a7b56ea374b"
PARENT = "d4714216250a5b0fe04dba3a200fe1453ca8c105"
ROOT = Path(__file__).resolve().parents[2]


@pytest.fixture(scope="session")
def historical_api(tmp_path_factory: pytest.TempPathFactory) -> Path:
    revision = os.environ.get("GLITCH_HEALTH_REVISION", FIX)
    assert revision in (PARENT, FIX), "select the pinned parent or fix revision"
    snapshot = tmp_path_factory.mktemp("historical-api")
    archive = subprocess.check_output(
        ["git", "archive", revision, "Cargo.toml", "api", "libs/core", "risk"],
        cwd=ROOT,
    )
    with tarfile.open(fileobj=BytesIO(archive)) as source:
        source.extractall(snapshot, filter="data")

    # Preserve the historical package sources and dependency declarations.
    # Cargo only needs the API and its two local dependencies for this build.
    manifest = snapshot / "Cargo.toml"
    content, replacements = re.subn(
        r"(?ms)^members = \[.*?^\]",
        'members = ["api", "libs/core", "risk"]',
        manifest.read_text(),
    )
    assert replacements == 1
    manifest.write_text(content)
    target = snapshot / "target"
    subprocess.run(
        ["cargo", "build", "--offline", "--package", "glitch-api", "--target-dir", str(target)],
        cwd=snapshot,
        check=True,
        timeout=600,
    )
    return target / "debug" / "glitch-api"


class HealthEndpoint(HTTPServer):
    def __init__(self) -> None:
        super().__init__(("127.0.0.1", 0), HealthHandler)
        self.responses: Queue[tuple[int, Queue[str]]] = Queue()


class HealthHandler(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        assert isinstance(self.server, HealthEndpoint)
        status, requests = self.server.responses.get_nowait()
        requests.put(self.path)
        self.send_response_only(status)
        self.send_header("Content-Length", "0")
        self.end_headers()


@pytest.fixture(scope="session")
def endpoint() -> Iterator[HealthEndpoint]:
    with HealthEndpoint() as server:
        worker = Thread(target=server.serve_forever)
        worker.start()
        try:
            yield server
        finally:
            server.shutdown()
            worker.join()


@settings(max_examples=40, derandomize=True, deadline=None)
@example(status=200)
@example(status=204)
@example(status=299)
@example(status=300)
@example(status=302)
@example(status=404)
@example(status=503)
@given(status=st.integers(min_value=200, max_value=599))
def test_health_exit_status(historical_api: Path, endpoint: HealthEndpoint, status: int) -> None:
    requests: Queue[str] = Queue()
    response = (status, requests)
    endpoint.responses.put(response)
    try:
        completed = subprocess.run(
            [str(historical_api), "health", "--url", f"http://127.0.0.1:{endpoint.server_port}/health"],
            env={"NO_PROXY": "*"},
            capture_output=True,
            text=True,
            timeout=10,
        )
        expected = 0 if 200 <= status < 300 else 1
        assert completed.returncode == expected, f"HTTP {status}: {completed.stderr}"
        assert requests.get_nowait() == "/health"
        assert requests.empty()
    finally:
        if not endpoint.responses.empty():
            endpoint.responses.get_nowait()
