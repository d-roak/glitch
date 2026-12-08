#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
test_dir=$(mktemp -d)
suffix=$(openssl rand -hex 6)
compose=(docker compose --project-name "glitch-terminal-smoke-$suffix" -f compose.terminal.yaml)
target_image="glitch-terminal-smoke-target:$suffix"
target_id=
cleanup() {
  "${compose[@]}" down --volumes
  if [[ -n "$target_id" ]]; then docker rm -f "$target_id"; fi
  docker image rm "$target_image" >/dev/null 2>&1 || true
  rm -r "$test_dir"
}
trap cleanup EXIT

# Disposable test values. The hashed password and CA are generated on the runner.
export TERMINAL_HOST=localhost TERMINAL_ORIGIN=https://localhost:8443 TERMINAL_WS_ORIGIN=wss://localhost:8443
export TERMINAL_SHARED_KEY
TERMINAL_SHARED_KEY=$(openssl rand -hex 32)
export TERMINAL_PASSWORD_HASH
TERMINAL_PASSWORD_HASH=$(docker run --rm caddy:2.11-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0 caddy hash-password --plaintext terminal-smoke-test)
export TERMINAL_ALLOWLIST="glitch-smoke-target-$suffix"
export TERMINAL_IDLE_SECONDS=3 TERMINAL_MAX_SECONDS=7
export TERMINAL_TEST_CA="$test_dir/root.crt"

docker build -f target.Dockerfile --target smoke-target --tag "$target_image" .
target_id=$(docker run -d --name "$TERMINAL_ALLOWLIST" --network none --cgroupns private --read-only --pids-limit 32 "$target_image")
"${compose[@]}" up -d --build
export TERMINAL_TEST_BROKER
TERMINAL_TEST_BROKER=$("${compose[@]}" ps -q terminal-broker)
copied=false
for attempt in {1..30}; do
  if "${compose[@]}" cp terminal:/data/caddy/pki/authorities/local/root.crt "$TERMINAL_TEST_CA" 2>/dev/null; then
    copied=true
    break
  fi
  sleep 1
done
if ! "$copied"; then
  "${compose[@]}" logs --no-color
  exit 1
fi
timeout 55s node compose-smoke.mjs
audit=$("${compose[@]}" logs --no-color terminal-broker)
for reason in 'browser disconnected' 'idle timeout' 'session timeout' 'broker shutdown'; do
  grep -F '"event":"terminal_session_end"' <<<"$audit" | grep -F "\"reason\":\"$reason\",\"cleanup\":\"confirmed\""
done
test "$(grep -cF '"event":"terminal_session_start"' <<<"$audit")" -eq 5
proxy_log=$("${compose[@]}" logs --no-color terminal)
grep -Fq 'http.log.error' <<<"$proxy_log"
if grep -Fiq 'smoke-redaction-canary' <<<"$proxy_log" || grep -Fq "$TERMINAL_SHARED_KEY" <<<"$proxy_log"; then
  printf '%s\n' 'Terminal credential appeared in Caddy logs' >&2
  exit 1
fi
