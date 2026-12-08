#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
test_dir=$(mktemp -d)
suffix=$(openssl rand -hex 6)
compose=(docker compose --project-name "glitch-terminal-smoke-$suffix" -f compose.terminal.yaml)
target_id=
cleanup() {
  "${compose[@]}" down --volumes
  if [[ -n "$target_id" ]]; then docker rm -f "$target_id"; fi
  rm -r "$test_dir"
}
trap cleanup EXIT

# Disposable test values. The hashed password and CA are generated on the runner.
export TERMINAL_HOST=localhost TERMINAL_ORIGIN=https://localhost:8443 TERMINAL_WS_ORIGIN=wss://localhost:8443
export TERMINAL_SHARED_KEY
TERMINAL_SHARED_KEY=$(openssl rand -hex 32)
export TERMINAL_PASSWORD_HASH
TERMINAL_PASSWORD_HASH=$(docker run --rm caddy:2.11-alpine caddy hash-password --plaintext terminal-smoke-test)
export TERMINAL_ALLOWLIST="glitch-smoke-target-$suffix"
export TERMINAL_TEST_CA="$test_dir/root.crt"

target_id=$(docker run -d --name "$TERMINAL_ALLOWLIST" --network none --label io.glitch.terminal=allow alpine:3.23 sleep 600)
"${compose[@]}" up -d --build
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
timeout 30s node compose-smoke.mjs
"${compose[@]}" logs --no-color terminal-broker | grep -F "\"user\":\"operator\",\"container\":\"$TERMINAL_ALLOWLIST\""
