"""Opt-in replay of the retired API health subcommand."""

import os
import subprocess
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

HISTORICAL_API = os.environ.get("GLITCH_HISTORICAL_API")
pytestmark = pytest.mark.skipif(HISTORICAL_API is None, reason="requires an isolated historical API binary")


@settings(derandomize=True, database=None, max_examples=16, deadline=None)
@given(status=st.one_of(st.integers(min_value=200, max_value=299), st.integers(min_value=400, max_value=599)))
def test_retired_health_probe_reports_http_outcome(status: int) -> None:
    assert HISTORICAL_API is not None
    requests: list[str] = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            requests.append(self.path)
            self.send_response(status)
            self.end_headers()

        def log_message(self, format: str, *args: object) -> None:
            pass

    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02})
        thread.start()
        try:
            url = f"http://127.0.0.1:{server.server_port}/health"
            result = subprocess.run(
                [HISTORICAL_API, "health", "--url", url],
                env={"PATH": "/usr/bin:/bin", "NO_PROXY": "127.0.0.1"},
                capture_output=True,
                timeout=5,
                check=False,
            )
        finally:
            server.shutdown()
            thread.join()

    assert result.returncode == (0 if status < 300 else 1)
    assert requests == ["/health"]
