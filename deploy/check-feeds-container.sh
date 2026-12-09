#!/bin/bash
set -euo pipefail

export GLITCH_FEEDS_MODE=mock GLITCH_FEEDS_HOST=glitch.test
export GLITCH_LAB_MODE=mock GLITCH_LAB_HOST=lab.test
export COMPOSE_PROFILES=lab
export COMPOSE_PROJECT_NAME=glitch-feeds-smoke-$$
export GLITCH_PROXY_NETWORK="$COMPOSE_PROJECT_NAME-proxy"
export COMPOSE_FILE=compose.yaml:deploy/proxy.compose.yaml:deploy/smoke-proxy.compose.yaml
token_directory=$(mktemp -d)
proxy_network_created=false
export GLITCH_FEEDS_PROXY_TOKEN_FILE="$token_directory/token"
export GLITCH_LAB_PROXY_TOKEN_FILE="$token_directory/lab-token"
cleanup() {
    local status=$?
    # Caddy can include injected proxy tokens in upstream error logs.
    if (( status != 0 )); then docker compose logs --tail 100 feeds lab || true; fi
    docker compose down --volumes || status=$?
    if "$proxy_network_created"; then docker network rm "$GLITCH_PROXY_NETWORK" || status=$?; fi
    rm -rf -- "$token_directory"
    exit "$status"
}
trap cleanup EXIT
openssl rand -hex 32 > "$GLITCH_FEEDS_PROXY_TOKEN_FILE"
openssl rand -hex 32 > "$GLITCH_LAB_PROXY_TOKEN_FILE"
chmod 0444 "$GLITCH_FEEDS_PROXY_TOKEN_FILE" "$GLITCH_LAB_PROXY_TOKEN_FILE"
export GLITCH_SMOKE_HOST_PATH="$token_directory/host-only"
touch "$GLITCH_SMOKE_HOST_PATH"

docker network create "$GLITCH_PROXY_NETWORK"
proxy_network_created=true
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
    test ! -e /run/glitch-runner
    test ! -e /run/secrets/feeds-proxy-token
'
docker inspect "$(docker compose ps -q lab)" \
    --format '{{.HostConfig.ReadonlyRootfs}} {{.HostConfig.NanoCpus}} {{.HostConfig.Memory}} {{.HostConfig.PidsLimit}}' |
    grep -Fx 'true 1000000000 536870912 64'

docker compose run --rm --no-deps -T --entrypoint sh strategy-runner -eu -c '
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
    test ! -w /tmp
    test ! -e /var/lib/glitch
    test ! -e /run/secrets
    test ! -S /var/run/docker.sock
    test ! -S /run/docker.sock
'

docker compose run --rm --no-deps -T --entrypoint python3 strategy-runner -I -S -B - \
    < deploy/check-runner-cgroups.py

cat > "$token_directory/test.compose.yaml" <<'YAML'
services:
  feeds:
    image: ${COMPOSE_PROJECT_NAME}-feeds-test
    build:
      target: feeds-test
  strategy-runner:
    tmpfs:
      - /landlock-probe:rw,noexec,nosuid,nodev,size=4k,mode=0777
YAML
docker compose -f compose.yaml -f "$token_directory/test.compose.yaml" run --no-deps --rm -T \
    --entrypoint python3 strategy-runner -I -S -B - < deploy/check-runner-filesystem.py
docker compose -f compose.yaml -f "$token_directory/test.compose.yaml" run --build --no-deps --rm -T \
    --entrypoint /usr/local/bin/glitch-feeds-tests -e GLITCH_BACKTEST_PYTHON=/usr/local/bin/python3 \
    feeds breakout_trial_runs_in_sandbox --ignored

docker compose exec -T feeds python3 -I -B - < deploy/check-runner-accounting.py

if [[ ${GLITCH_DASHBOARD_BROWSER_SMOKE:-0} == 1 ]]; then
    GLITCH_FEEDS_TEST_IP=$(docker inspect "$(docker compose ps -q feeds)" \
        --format "{{(index .NetworkSettings.Networks \"${COMPOSE_PROJECT_NAME}_default\").IPAddress}}") \
        node deploy/check-backtest-form.mjs
fi

python3 - <<'PY'
import json
import os
from pathlib import Path
import subprocess
import time

token = Path(os.environ["GLITCH_FEEDS_PROXY_TOKEN_FILE"]).read_text().strip()

def request(path, status, payload=None, *, host="glitch.test", origin="https://glitch.test",
            credential=token, service="feeds", method="GET", extra_header="", through_proxy=False):
    command = [
        "docker", "compose", "exec", "-T", service, "curl",
        "--silent", "--show-error", "--noproxy", "*", "--max-time", "5",
        "--write-out", "\n%{http_code}", "-H", f"Host: {host}",
    ]
    if method != "GET":
        command += ["-X", method]
    if payload is not None or method != "GET":
        command += ["-H", f"Origin: {origin}"]
    if payload is not None:
        command += ["--json", json.dumps(payload)]
    header = ""
    if credential is not None:
        command += ["-H", "@-"]
        header = f"X-Glitch-Proxy-Token: {credential}\n"
    header += extra_header
    server = "smoke-proxy" if through_proxy else "127.0.0.1"
    response = subprocess.run(
        command + [f"http://{server}:8080{path}"],
        input=header, capture_output=True, check=True, text=True,
    ).stdout
    body, code = response.rsplit("\n", 1)
    assert int(code) == status, (path, code, body)
    return body

assert 'id="root"' in request("/", 200)
assert json.loads(request("/api/health", 200))["mock"] is True
proxy = {"through_proxy": True, "credential": "untrusted-client-value"}
assert json.loads(request("/api/health", 200, **proxy))["mock"] is True
assert json.loads(request("/api/lab/studies", 200, host="lab.test", **proxy))["mock"] is True
for path in ("/docs", "/docs/", "/docs/contributing/docs-style.html"):
    assert "<main" in request(path, 200, **proxy)
assert "<h1>Glitch guide</h1>" in request("/docs/", 200, host="lab.test", **proxy)
assert "Documentation style" in request("/docs/search.json", 200, **proxy)
assert "/docs/contributing/docs-style.html" in request("/docs/llms.txt", 200, **proxy)
assert "const samples = [2, 4, 6]" in request("/docs/llms-full.txt", 200, **proxy)
request("/docs/missing.html", 404, **proxy)
request("/docs", 403, credential=None)
request("/docs", 404, method="POST", **proxy)
request("/api/health", 403, host="unexpected.test")
request("/", 403, credential=None)
markets_path = "/api/markets"
request(markets_path, 403, credential=None)
request(markets_path, 403, credential="0" * 64)
request(markets_path, 403, host="unexpected.test")
request(markets_path, 403, extra_header="Origin: https://unexpected.test\n")
request(markets_path, 405, method="POST")
catalog = json.loads(request(markets_path, 200))
assert catalog["mock"] and catalog["label"] == "MOCK DATA"
assert {pair["class"] for pair in catalog["markets"]} == {"crypto"}
assert len(catalog["markets"][0]["venues"]) == 3
market_path = f'{markets_path}/{catalog["markets"][0]["pair"]}'
pamm_pairs = [pair for pair in catalog["markets"] if pair["pair"] == "ETH-USDC"]
assert len(pamm_pairs) == 1
pamm_pair = pamm_pairs[0]
assert {venue["id"] for venue in pamm_pair["venues"]} == {"mock-pamm-a", "mock-pamm-b", "mock-amm", "mock-v3"}
for venue in pamm_pair["venues"]:
    assert 'id="root"' in request(f'/markets/ETH-USDC/{venue["id"]}', 200)
    request(f'/data/markets/ETH-USDC/{venue["id"]}', 308)
assert {venue["kind"] for venue in pamm_pair["venues"]} == {"pamm", "amm"}
pamm_book = json.loads(request(f"{markets_path}/ETH-USDC/venues/mock-pamm-b/book", 200, **proxy))
assert pamm_book["mock"] and pamm_book["quotes"] and len(pamm_book["failures"]) == 2
assert pamm_book["time_basis"] == "block"
amm_book = json.loads(request(f"{markets_path}/ETH-USDC/venues/mock-amm/book", 200, **proxy))
assert amm_book["curve"] == "constant_product" and len(amm_book["quotes"]) == 5
v3_book = json.loads(request(f"{markets_path}/ETH-USDC/venues/mock-v3/book", 200, **proxy))
assert v3_book["curve"] == "concentrated_liquidity" and len(v3_book["quotes"]) == 5
eth_quotes = json.loads(request(f"{markets_path}/ETH-USDC/quotes?size=0.1&window=5m", 200, **proxy))
assert {row["venue"] for row in eth_quotes["ranking"]} == {"mock-amm", "mock-pamm-a", "mock-pamm-b", "mock-v3"}
assert eth_quotes["reference_mid"]["venue"] == "mock-amm"
for venue in eth_quotes["venues"]:
    assert len(venue["points"]) == 5
    assert all(point["bid"]["status"] == point["ask"]["status"] == "ok" for point in venue["points"])
eth_depth = json.loads(request(f"{markets_path}/ETH-USDC/depth", 200, **proxy))
assert eth_depth["reference_mid"]["venue"] == "mock-amm"
assert {row["venue"]: row["status"] for row in eth_depth["venues"]} == {
    "mock-amm": "ok", "mock-v3": "ok", "mock-pamm-a": "not_supported", "mock-pamm-b": "not_supported",
}
book = json.loads(request(f"{market_path}/venues/hyperliquid/book", 200))
assert book["status"] == "ok" and book["bids"] and book["asks"]
candles = json.loads(request(f"{market_path}/venues/coinbase/candles?interval=15m", 200))
assert candles["candles"] and candles["interval_ms"] == 900_000
quotes = json.loads(request(f"{market_path}/quotes?size=0.1&window=5m", 200))
assert len(quotes["ranking"]) == 3 and all(len(venue["points"]) == 5 for venue in quotes["venues"])
depth = json.loads(request(f"{market_path}/depth", 200))
assert depth["reference_mid"]["venue"] == "coinbase" and len(depth["venues"]) == 3
template = json.loads(request("/api/strategies/breakout", 200))
draft = {"name": "Container smoke test", "source": template["source"]}
request("/api/strategies", 403, draft, credential=None)
request("/api/strategies", 403, draft, credential="0" * 64)
request("/api/strategies", 403, draft, origin="https://unexpected.test")
request("/api/strategies", 403, draft, origin="https://unexpected.test", **proxy)
draft = json.loads(request("/api/strategies", 201, draft, **proxy))
def archive_default(feed_id):
    deadline = time.monotonic() + 120
    while time.monotonic() < deadline:
        catalog = json.loads(request("/api/backtests/archives", 200))
        assert catalog["mock"] is True
        for archive in catalog["archives"]:
            if archive["id"] == feed_id and archive["end"] - archive["start"] == 48 * 3_600_000:
                return archive
        time.sleep(0.5)
    raise AssertionError(f"No 48-hour archive for {feed_id}: {catalog}")


default = archive_default("hl-btc-1h")


def enqueue(draft, params=None):
    trial = json.loads(request(f"/api/strategies/{draft['id']}/backtests", 202, {
        "version": draft["version"], "feed_id": default["id"], "start": default["start"],
        "end": default["end"], "fee_bps": 4.5, "params": params,
    }, **proxy))
    return f"/api/backtests/{trial['backtest_id']}"


def await_trial(path):
    deadline = time.monotonic() + 140
    while time.monotonic() < deadline:
        result = json.loads(request(path, 200, **proxy))
        if result["state"] not in {"queued", "running"}:
            return result
        time.sleep(0.25)
    raise AssertionError(f"Trial still pending: {result}")


def make_draft(name, body):
    source = "from array import array\nclass Test:\n def signal(self, batch, params):\n"
    source += "\n".join("  " + line for line in body.strip().splitlines())
    return json.loads(request("/api/strategies", 201, {"name": name, "source": source}))


def run_trial(draft, params=None):
    return await_trial(enqueue(draft, params))


def run_source(name, body, params=None):
    return run_trial(make_draft(name, body), params)


def restart_count():
    container = subprocess.check_output(
        ["docker", "compose", "ps", "--all", "-q", "strategy-runner"], text=True
    ).strip()
    return int(subprocess.check_output(
        ["docker", "inspect", "-f", "{{.RestartCount}}", container], text=True
    ))


def wait_for_restart(previous, count=1):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        current = restart_count()
        if current >= previous + count:
            return current
        time.sleep(0.25)
    raise AssertionError("runner did not exit and restart after its job")


before = restart_count()
result = run_trial(draft)
assert result["state"] == "done", result
initial_data_hash = result["data_sha256"]
assert result["summary"]["trades"] >= 1, result
assert result["mock"] is True and result["live_eligible"] is False, result
assert len(result["data_sha256"]) == 64 and len(result["equity"]) == 49, result
assert restart_count() >= before + 4, "full run and prefixes shared a container lifetime"

before = wait_for_restart(before, 5)
result = run_source("Isolation and limits", """
import errno, os, socket, ctypes
assert not os.environ
assert not os.path.exists(HOST_CANARY)
assert not os.path.exists('/var/lib/glitch-lab')
assert not os.path.exists('/var/lib/glitch/mock/jobs.sqlite3')
assert not os.path.exists('/var/lib/glitch')
assert not os.path.exists('/run/secrets')
assert not os.path.exists('/var/run/docker.sock')
for attempt in (socket.socket, lambda: socket.socket(socket.AF_UNIX), os.fork):
 try:
  attempt()
 except PermissionError:
  pass
 else:
  raise AssertionError('socket or process creation allowed')
libc = ctypes.CDLL('libc.so.6', use_errno=True)
for name, arguments in (
 ('shmget', (0, 0, 0)), ('msgget', (0, 0)), ('semget', (0, -1, 0)),
 ('mq_open', (b'/invalid/name', 0)), ('memfd_create', (b'probe', 0)),
):
 assert getattr(libc, name)(*arguments) == -1 and ctypes.get_errno() == errno.EPERM
assert os.getppid() == 1
for action in (lambda: os.listdir('/proc/1/fd'), lambda: open('/proc/1/mem', 'r+b')):
 try:
  action()
 except PermissionError:
  pass
 else:
  raise AssertionError('PID 1 is accessible')
for fd in range(3, 64):
 try:
  os.fstat(fd)
 except OSError as error:
  assert error.errno == errno.EBADF
 else:
  raise AssertionError('worker inherited a descriptor')
try:
 open('/app/worker.py', 'wb')
except OSError as error:
 assert error.errno in (errno.EROFS, errno.EACCES)
else:
 raise AssertionError('worker file is writable')
import fcntl, signal
flags = fcntl.fcntl(1, fcntl.F_GETFL)
for command, argument in (
 (fcntl.F_SETOWN, 1), (getattr(fcntl, 'F_SETOWN_EX', 15), 0),
 (fcntl.F_SETSIG, signal.SIGSTOP), (fcntl.F_SETLEASE, fcntl.F_WRLCK),
 (fcntl.F_NOTIFY, 1), (fcntl.F_SETFL, flags | os.O_ASYNC),
):
 try:
  fcntl.fcntl(1, command, argument)
 except PermissionError as error:
  assert error.errno == errno.EPERM
 else:
  raise AssertionError('signal-capable fcntl command allowed')
try:
 bytearray(256 * 1024 * 1024)
except MemoryError:
 pass
else:
 raise AssertionError('address space limit did not apply')
return array('b', [0] * len(batch.candles))
""".replace("HOST_CANARY", repr(os.environ["GLITCH_SMOKE_HOST_PATH"])))
assert result["state"] == "done", result
before = wait_for_restart(before, 5)
result = run_source("Prefix filesystem and resource isolation", """
import errno, os
stat = os.stat('/tmp')
baseline = (stat.st_ino, stat.st_mtime_ns, stat.st_ctime_ns)
paths = [
 '/tmp', '/', '/app', '/dev', '/dev/mqueue', '/dev/shm', '/dev/pts',
 '/run', '/run/glitch-runner', '/var/tmp', '/proc', '/sys', '/home',
]
if len(batch.candles) == 48:
 pressure = bytearray(b'x') * (8 * 1024 * 1024)
 assert sum(range(1_000_000)) > len(pressure)
 for directory in paths:
  if not os.path.isdir(directory):
   continue
  for index in range(3):
   marker = os.path.join(directory, 'glitch-prefix-marker-' + str(index))
   try:
    with open(marker, 'x') as stream:
     stream.write('full-run state')
   except OSError as error:
    assert error.errno in (errno.EACCES, errno.EROFS, errno.EPERM, errno.ENOENT)
   else:
    raise AssertionError('full pass allocated an inode: ' + marker)
 try:
  os.utime('/tmp', (1, 1))
 except PermissionError:
  pass
 else:
  raise AssertionError('full pass changed scratch timestamps')
for action in (
 lambda: os.listdir('/proc'), lambda: os.listdir('/sys'), lambda: os.listdir('/etc'),
 lambda: open('/proc/self/status'), lambda: open('/etc/passwd'),
 lambda: open('/sys/fs/cgroup/cpu.stat'), lambda: open('/sys/fs/cgroup/memory.current'),
 lambda: open('/sys/fs/cgroup/memory.peak'), lambda: open('/sys/fs/cgroup/memory.events'),
):
 try:
  action()
 except PermissionError:
  pass
 else:
  raise AssertionError('worker read an out-of-policy path')
stat = os.stat('/tmp')
assert (stat.st_ino, stat.st_mtime_ns, stat.st_ctime_ns) == baseline
for directory in paths:
 for index in range(3):
  assert not os.path.exists(os.path.join(directory, 'glitch-prefix-marker-' + str(index)))
return array('b', [0] * len(batch.candles))
""")
assert result["state"] == "done", result

# Use a biased full-window signal and attempt to communicate it with a
# metadata-only lookup in each kernel filesystem. The gate must reject it.
result = run_source("Kernel metadata cannot carry a lookahead signal", """
import os, time
pairs = [
 ('/proc/1/mountstats', '/proc/1/numa_maps'),
 ('/proc/sys/fs/pipe-max-size', '/proc/sys/fs/pipe-user-pages-soft'),
 ('/sys/class/net/lo/ifalias', '/sys/class/net/lo/addr_assign_type'),
]
if len(batch.candles) == 48:
 for chosen, unused in pairs:
  os.stat(chosen)
 time.sleep(1.2)
 signal = 1
else:
 samples = [(os.stat(chosen).st_ctime_ns, os.stat(unused).st_ctime_ns) for chosen, unused in pairs]
 now = time.time_ns()
 signal = int(any(older < now - 800_000_000 <= recent for older, recent in samples))
return array('b', [signal] * len(batch.candles))
""")
assert result["state"] == "failed" and "Lookahead check failed" in result["error"], result
assert result["summary"] is None, result
result = run_source("Causal funding cutoffs", """
assert all(event.time_ms < batch.candles[-1].end_ms for event in batch.funding)
return array('b', [0] * len(batch.candles))
""")
assert result["state"] == "done", result

before = wait_for_restart(before)
path = enqueue(make_draft("Cancel running strategy", "import time\ntime.sleep(30)"))
container = subprocess.check_output(
    ["docker", "compose", "ps", "--all", "-q", "strategy-runner"], text=True
).strip()
deadline = time.monotonic() + 14
while time.monotonic() < deadline:
    top = subprocess.run(["docker", "top", container, "-eo", "pid,args"], capture_output=True, text=True)
    if "/app/worker.py" in top.stdout:
        break
    time.sleep(0.1)
else:
    raise AssertionError(("strategy worker did not start", top.stderr, request(path, 200)))
before = restart_count()
request(f"{path}/cancel", 202, method="POST")
result = await_trial(path)
assert result["state"] == "cancelled" and result["summary"] is None, result
deadline = time.monotonic() + 4
while time.monotonic() < deadline:
    top = subprocess.run(["docker", "top", container, "-eo", "pid,args"], capture_output=True, text=True)
    if top.returncode == 0 and "/app/worker.py" not in top.stdout:
        break
    time.sleep(0.1)
else:
    raise AssertionError("cancelled worker survived the closed job socket")
wait_for_restart(before)

for name, source, error in (
    ("Hangs", "import time\ntime.sleep(30)", "wall-clock budget"),
    ("CPU bound", "while True: pass", "before returning valid signals"),
    ("Invalid signals", "return array('b', [2] * len(batch.candles))", "before returning valid signals"),
    ("Wrong return type", "return [0] * len(batch.candles)", "before returning valid signals"),
    ("Future funding", "return array('b', [int(len(batch.funding) > 12)] * len(batch.candles))",
     "Lookahead check failed"),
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
# Reproduce a supervisor exiting abruptly after binding and before accepting.
subprocess.run(
    ["docker", "compose", "exec", "-T", "feeds", "python3", "-I", "-B", "-"],
    input="""
import os
import socket
from pathlib import Path
from glitch.sandbox import _listener_lease
from glitch.sandbox._protocol import SOCKET_PATH

with _listener_lease(Path(SOCKET_PATH)), socket.socket(socket.AF_UNIX) as listener:
    listener.bind(SOCKET_PATH)
    listener.listen()
    os._exit(0)
""",
    text=True,
    check=True,
)
subprocess.run(
    ["docker", "compose", "exec", "-T", "feeds", "test", "-S", "/run/glitch-runner/runner.sock"],
    check=True,
)
subprocess.run(["docker", "compose", "start", "strategy-runner"], check=True)
recovered = run_trial(draft)
assert recovered["state"] == "done", recovered
assert recovered["data_sha256"] == initial_data_hash, recovered
print("Orphaned runner socket recovered without restarting feeds.", flush=True)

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
request(studies, 405, **lab, method="POST", origin="https://lab.test")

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
