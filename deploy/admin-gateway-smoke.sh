#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
project="glitch-admin-smoke-$(openssl rand -hex 6)"
test_dir=$(mktemp -d)
export GLITCH_HOST_ENV_FILE="$test_dir/inventory.env"
export GLITCH_FEEDS_PROXY_TOKEN_FILE=/dev/null
export GLITCH_DOCKER_SOCKET_GID=10001
export GLITCH_ADMIN_GATEWAY_NETWORK="$project"
compose=(docker compose --env-file /dev/null --project-name "$project" -f compose.yaml
  -f deploy/admin-gateway.compose.yaml -f "$test_dir/compose.yaml" --profile admin-gateway)

cleanup() {
  local failed=0
  "${compose[@]}" down --volumes --rmi local || failed=1
  docker network rm "$project" || failed=1
  rm -r "$test_dir" || failed=1
  return "$failed"
}
trap cleanup EXIT

umask 077
printf 'GLITCH_HOST_ORIGIN=https://admin.example.net\nGLITCH_HOST_SECRET=%s\n' \
  "$(openssl rand -hex 32)" > "$GLITCH_HOST_ENV_FILE"
cat > "$test_dir/compose.yaml" <<'YAML'
services:
  docker-socket-proxy:
    volumes:
      - /dev/null:/run/docker.sock:ro
YAML

docker network create --internal "$project"
"${compose[@]}" config --quiet
"${compose[@]}" up --detach --build --wait --wait-timeout 60 glitch-host docker-socket-proxy
"${compose[@]}" exec -T glitch-host test -S /run/glitch-docker/api.sock
"${compose[@]}" exec -T glitch-host timeout 15 bash -es <<'PROBE'
probe() {
  local expected=$1 status header
  shift
  exec 3<>/dev/tcp/glitch-host/38740
  {
    printf 'GET /api/system/terminal HTTP/1.1\r\nHost: admin.example.net\r\n'
    for header in "$@"; do printf '%s\r\n' "$header"; done
    printf 'Connection: close\r\n\r\n'
  } >&3
  read -r status <&3
  exec 3>&-
  if [[ "$status" != "HTTP/1.1 $expected "* ]]; then
    printf 'Expected HTTP %s, received %s\n' "$expected" "$status" >&2
    return 1
  fi
  printf 'HTTP %s\n' "$expected"
}

probe 401
probe 403 "X-Glitch-Host-Secret: $GLITCH_HOST_SECRET" 'Origin: https://foreign.example.net'
probe 200 "X-Glitch-Host-Secret: $GLITCH_HOST_SECRET" 'Origin: https://admin.example.net'
PROBE
