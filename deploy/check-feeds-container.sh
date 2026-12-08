#!/bin/bash
set -euo pipefail

export GLITCH_FEEDS_MODE=mock GLITCH_FEEDS_HOST=glitch.test
export GLITCH_LAB_MODE=mock GLITCH_LAB_HOST=lab.test
export COMPOSE_PROFILES=lab
export COMPOSE_PROJECT_NAME=glitch-feeds-smoke-$$
token_directory=$(mktemp -d)
export GLITCH_FEEDS_PROXY_TOKEN_FILE="$token_directory/token"
export GLITCH_LAB_PROXY_TOKEN_FILE="$token_directory/lab-token"
cleanup() {
    local status=$?
    if (( status != 0 )); then docker compose logs --tail 100 feeds lab || true; fi
    docker compose down --volumes || status=$?
    rm -rf -- "$token_directory"
    exit "$status"
}
trap cleanup EXIT
openssl rand -hex 32 > "$GLITCH_FEEDS_PROXY_TOKEN_FILE"
openssl rand -hex 32 > "$GLITCH_LAB_PROXY_TOKEN_FILE"
chmod 0444 "$GLITCH_FEEDS_PROXY_TOKEN_FILE" "$GLITCH_LAB_PROXY_TOKEN_FILE"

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

docker compose exec -T lab sh -eu -c '
    test "$(id -u)" = 10001
    grep -Eq "^CapEff:[[:space:]]+0+$" /proc/self/status
    grep -Eq "^NoNewPrivs:[[:space:]]+1$" /proc/self/status
    test ! -S /var/run/docker.sock
    test ! -w /
    test ! -w /var/lib/glitch-lab
    test ! -e /run/secrets/feeds-proxy-token
'
docker inspect "$(docker compose ps -q lab)" \
    --format '{{.HostConfig.ReadonlyRootfs}} {{.HostConfig.NanoCpus}} {{.HostConfig.Memory}} {{.HostConfig.PidsLimit}}' |
    grep -Fx 'true 1000000000 536870912 64'

python3 - <<'PY'
import datetime
import json
import os
from pathlib import Path
import subprocess
import time

token = Path(os.environ["GLITCH_FEEDS_PROXY_TOKEN_FILE"]).read_text().strip()

def request(path, status, payload=None, *, host="glitch.test", origin="https://glitch.test",
            credential=token, service="feeds", method="GET", extra_header=""):
    command = [
        "docker", "compose", "exec", "-T", service, "curl",
        "--silent", "--show-error", "--noproxy", "*", "--max-time", "5",
        "--write-out", "\n%{http_code}", "-H", f"Host: {host}",
    ]
    if method != "GET":
        command += ["-X", method]
    if payload is not None:
        command += ["-H", f"Origin: {origin}", "--json", json.dumps(payload)]
    header = ""
    if credential is not None:
        command += ["-H", "@-"]
        header = f"X-Glitch-Proxy-Token: {credential}\n"
    header += extra_header
    response = subprocess.run(
        command + [f"http://127.0.0.1:8080{path}"],
        input=header, capture_output=True, check=True, text=True,
    ).stdout
    body, code = response.rsplit("\n", 1)
    assert int(code) == status, (path, code, body)
    return body

assert 'id="root"' in request("/", 200)
assert json.loads(request("/api/health", 200))["mock"] is True
request("/api/health", 403, host="unexpected.test")
request("/", 403, credential=None)
template = json.loads(request("/api/strategies/breakout", 200))
draft = {"name": "Container smoke test", "source": template["source"]}
request("/api/strategies", 403, draft, credential=None)
request("/api/strategies", 403, draft, credential="0" * 64)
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

lab_token = Path(os.environ["GLITCH_LAB_PROXY_TOKEN_FILE"]).read_text().strip()
lab = {"service": "lab", "host": "lab.test", "credential": lab_token}
assert 'id="root"' in request("/studies", 200, **lab)
studies = "/api/lab/studies"
# Match the documented same-origin split: dashboard pages go to feeds and
# only /api/lab/* goes to Lab.
def dashboard_request(path):
    return request(path, 200, **(lab if path.startswith("/api/lab/") else {}))

lab_studies = json.loads(dashboard_request(studies))
assert lab_studies["mock"] is True
run_id = lab_studies["runs"][0]["id"]
assert 'id="root"' in dashboard_request(f"/strategies/lab/{run_id}")
coverage_page = "/api/lab/coverage"
calibration_page = f"/api/lab/calibration/{run_id}"
assert "<h1>Dataset coverage</h1>" in dashboard_request(coverage_page)
assert "not computed" in dashboard_request(calibration_page)
for report in [coverage_page, calibration_page]:
    request(report, 403, **(lab | {"credential": None}))
request(studies, 403, **(lab | {"credential": None}))
request(studies, 403, **(lab | {"credential": token}))
request(studies, 403, **(lab | {"host": "unexpected.test"}))
request(studies, 403, **lab, extra_header=f"X-Glitch-Proxy-Token: {lab_token}\n")
request(studies, 405, **lab, method="POST")

connectors = json.loads(request("/api/connectors", 200))["connectors"]
binance = next(connector for connector in connectors if connector["kind"] == "binance_klines")
request("/api/feeds", 201, {
    "id": "user-spot-smoke", "connector": "binance_klines", "instrument": "ETHUSDT",
    "interval_minutes": 60, "start": "2025-01-31",
    "terms_acceptance": binance["terms_notice"]["version"],
})
sync = json.loads(request("/api/feeds/user-spot-smoke/sync", 202, {"period": "2025-01"}))
for _ in range(60):
    jobs = json.loads(request("/api/jobs", 200))["jobs"]
    job = next(item for item in jobs if item["id"] == sync["job_id"])
    if job["state"] not in {"queued", "running"}:
        break
    time.sleep(0.5)
assert job["state"] == "done", job
assert job["buckets_done"] == job["buckets_total"] > 0, job
PY
