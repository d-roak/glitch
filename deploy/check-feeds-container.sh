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

docker compose exec -T strategy-runner sh -eu -c '
    test "$(id -u)" = 10001
    grep -Eq "^CapEff:[[:space:]]+0+$" /proc/self/status
    grep -Eq "^NoNewPrivs:[[:space:]]+1$" /proc/self/status
    test "$(ls /sys/class/net)" = lo
    test "$(cat /sys/fs/cgroup/memory.max)" = 134217728
    test "$(cat /sys/fs/cgroup/memory.swap.max)" = 0
    test "$(cat /sys/fs/cgroup/pids.max)" = 16
    test "$(cat /sys/fs/cgroup/cpu.max)" = "100000 100000"
    test ! -w /
    test ! -w /run/glitch-runner
    test -w /tmp
    test ! -e /var/lib/glitch
    test ! -e /run/secrets
    test ! -S /var/run/docker.sock
    test ! -S /run/docker.sock
'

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
def run_trial(draft):
    trial = json.loads(request(f"/api/strategies/{draft['id']}/backtests", 202, {
        "version": draft["version"], "feed_id": "hl-btc-1h", "start": start,
        "end": start + 48 * 3_600_000, "fee_bps": 4.5, "params": None,
    }))
    path = f"/api/backtests/{trial['backtest_id']}"
    deadline = time.monotonic() + 35
    while time.monotonic() < deadline:
        result = json.loads(request(path, 200))
        if result["state"] not in {"queued", "running"}:
            return result
        time.sleep(0.25)
    raise AssertionError(f"Trial still pending: {result}")


def run_source(name, body):
    source = "from array import array\nclass Test:\n def signal(self, batch, params):\n"
    source += "\n".join("  " + line for line in body.strip().splitlines())
    draft = json.loads(request("/api/strategies", 201, {"name": name, "source": source}))
    return run_trial(draft)


def restart_count():
    container = subprocess.check_output(
        ["docker", "compose", "ps", "--all", "-q", "strategy-runner"], text=True
    ).strip()
    return int(subprocess.check_output(
        ["docker", "inspect", "-f", "{{.RestartCount}}", container], text=True
    ))


def wait_for_restart(previous):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        current = restart_count()
        if current > previous:
            return current
        time.sleep(0.25)
    raise AssertionError("runner did not exit and restart after its job")


before = restart_count()
result = run_trial(draft)
assert result["state"] == "done", result
assert result["summary"]["trades"] == 1, result
assert result["mock"] is True and result["live_eligible"] is False, result
assert len(result["data_sha256"]) == 64 and len(result["equity"]) == 49, result

before = wait_for_restart(before)
result = run_source("Isolation and limits", """
import errno, os, socket, ctypes
assert not os.environ
assert not os.path.exists('/var/lib/glitch')
assert not os.path.exists('/run/secrets')
assert not os.path.exists('/var/run/docker.sock')
assert not os.path.exists('/tmp/job-marker')
with open('/tmp/job-marker', 'w') as stream:
 stream.write('previous job')
for attempt in (socket.socket, lambda: socket.socket(socket.AF_UNIX), os.fork):
 try:
  attempt()
 except PermissionError:
  pass
 else:
  raise AssertionError('socket or process creation allowed')
for name in ('shmget', 'memfd_create'):
 libc = ctypes.CDLL('libc.so.6', use_errno=True)
 assert getattr(libc, name)(0, 0, 0) == -1 and ctypes.get_errno() == errno.EPERM
try:
 os.listdir('/proc/' + str(os.getppid()) + '/fd')
except PermissionError:
 pass
else:
 raise AssertionError('supervisor descriptors are accessible')
try:
 bytearray(256 * 1024 * 1024)
except MemoryError:
 pass
else:
 raise AssertionError('address space limit did not apply')
try:
 open('/tmp/size', 'wb').write(b'x' * (2 * 1024 * 1024))
except OSError as error:
 assert error.errno == errno.EFBIG
else:
 raise AssertionError('file size limit did not apply')
return array('b', [0] * len(batch.candles))
""")
assert result["state"] == "done", result
before = wait_for_restart(before)
result = run_source("Fresh lifetime", """
import os
assert not os.path.exists('/tmp/job-marker')
return array('b', [0] * len(batch.candles))
""")
assert result["state"] == "done", result
wait_for_restart(before)

for name, source, error in (
    ("Hangs", "import time\ntime.sleep(30)", "wall-clock budget"),
    ("Oversized result", "return array('b', [0] * 100000)", "before returning valid signals"),
    ("Future data", "return array('b', [int(len(batch.candles) == 48)] * len(batch.candles))",
     "Lookahead check failed"),
):
    result = run_source(name, source)
    assert result["state"] == "failed" and error in result["error"], result
    assert result["summary"] is None, result

subprocess.run(["docker", "compose", "stop", "strategy-runner"], check=True)
result = run_trial(draft)
assert result["state"] == "failed" and "no container connected" in result["error"], result
assert result["summary"] is None, result

lab_token = Path(os.environ["GLITCH_LAB_PROXY_TOKEN_FILE"]).read_text().strip()
lab = {"service": "lab", "host": "lab.test", "credential": lab_token}
assert 'id="root"' in request("/studies", 200, **lab)
studies = "/api/lab/studies"
assert json.loads(request(studies, 200, **lab))["mock"] is True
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
