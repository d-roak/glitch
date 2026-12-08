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
