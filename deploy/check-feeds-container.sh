#!/bin/bash
set -euo pipefail

export GLITCH_FEEDS_MODE=mock GLITCH_FEEDS_HOST=glitch.test
export COMPOSE_PROJECT_NAME=glitch-feeds-smoke-$$
cleanup() {
    local status=$?
    if (( status != 0 )); then docker compose logs --tail 100 feeds || true; fi
    docker compose down --volumes
}
trap cleanup EXIT

docker compose up --build --wait --wait-timeout 180
docker compose exec -T feeds sh -eu -c '
    test "$(id -u)" = 10001
    grep -Eq "^CapEff:[[:space:]]+0+$" /proc/self/status
    grep -Eq "^NoNewPrivs:[[:space:]]+1$" /proc/self/status
    test ! -S /var/run/docker.sock
    test ! -S /run/docker.sock
    test ! -w /
    test -w /var/lib/glitch/mock
'

python3 - <<'PY'
import datetime
import json
import subprocess
import time

def request(path, status, payload=None, *, host="glitch.test", origin="https://glitch.test"):
    command = [
        "docker", "compose", "exec", "-T", "feeds", "curl",
        "--silent", "--show-error", "--noproxy", "*", "--max-time", "5",
        "--write-out", "\n%{http_code}", "-H", f"Host: {host}",
    ]
    if payload is not None:
        command += ["-H", f"Origin: {origin}", "--json", json.dumps(payload)]
    response = subprocess.check_output(command + [f"http://127.0.0.1:8080{path}"], text=True)
    body, code = response.rsplit("\n", 1)
    assert int(code) == status, (path, code, body)
    return body

assert 'id="root"' in request("/", 200)
assert json.loads(request("/api/health", 200))["mock"] is True
request("/api/health", 403, host="unexpected.test")
template = json.loads(request("/api/strategies/breakout", 200))
draft = {"name": "Container smoke test", "source": template["source"]}
request("/api/strategies", 403, draft, origin="https://unexpected.test")
draft = json.loads(request("/api/strategies", 201, draft))
start = int(datetime.datetime(2026, 2, 27, tzinfo=datetime.timezone.utc).timestamp()) * 1_000
trial = json.loads(request(f"/api/strategies/{draft['id']}/backtests", 202, {
    "version": draft["version"], "feed_id": "hl-btc-1h", "start": start,
    "end": start + 48 * 3_600_000, "fee_bps": 4.5, "params": None,
}))
path = f"/api/backtests/{trial['backtest_id']}"
for _ in range(40):
    result = json.loads(request(path, 200))
    if result["state"] not in {"queued", "running"}:
        break
    time.sleep(0.25)
assert result["state"] == "failed", result
assert result["error"].startswith("sandbox supervisor unavailable:"), result
assert result["summary"] is None, result
PY
