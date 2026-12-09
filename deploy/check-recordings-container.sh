#!/bin/bash
set -euo pipefail

export GLITCH_FEEDS_PROXY_TOKEN_FILE=/dev/null
export COMPOSE_PROJECT_NAME=glitch-recordings-smoke-$$
export GLITCH_RECORDINGS_VOLUME="$COMPOSE_PROJECT_NAME"
compose=(docker compose -f compose.yaml -f deploy/recordings.compose.yaml --profile recordings)
trap 'docker volume rm "$GLITCH_RECORDINGS_VOLUME" >/dev/null' EXIT

create_volume() {
    docker volume create --driver local --opt type=tmpfs --opt device=tmpfs \
        --opt "o=size=$1,uid=10001,gid=10001,mode=0750" "$GLITCH_RECORDINGS_VOLUME" >/dev/null
}

"${compose[@]}" build recordings-import
create_volume 257m
if "${compose[@]}" run --rm --no-deps -T recordings-import normalized hyperliquid BTC </dev/null; then
    echo 'oversized recordings volume accepted' >&2
    exit 1
else
    status=$?
    test "$status" -eq 78
fi
docker volume rm "$GLITCH_RECORDINGS_VOLUME" >/dev/null

# One mount and one process per venue so database overhead and peak memory
# can be compared on the same synthetic load. A tmpfs mount disappears on stop.
for stream in 'hyperliquid BTC' 'coinbase BTC-USD' 'binance BTCUSDC'; do
    read -r venue instrument <<< "$stream"
    create_volume 256m
    python3 -c '
import json
import time
now = time.time_ns() // 1_000_000
for offset in range(1000, 0, -1):
    record = {"received_ms": now - offset, "venue_ms": None,
              "event": {"kind": "ticker", "price": "100.25"}}
    print(json.dumps(record))
' | "${compose[@]}" run --rm --no-deps -T --entrypoint sh recordings-import -eu -c '
        test "$(id -u)" = 10001
        test "$(ls /sys/class/net)" = lo
        test "$(cat /sys/fs/cgroup/memory.max)" = 134217728
        test "$(cat /sys/fs/cgroup/memory.swap.max)" = 0
        test "$(cat /sys/fs/cgroup/cpu.max)" = "50000 100000"
        test "$(cat /sys/fs/cgroup/pids.max)" = 16
        test ! -w /
        test ! -e /run/secrets
        test ! -e /run/glitch-runner
        /usr/local/bin/recordings-import normalized "$1" "$2"
        archive=/var/lib/glitch-recordings/market-recordings.sqlite3
        test -s "$archive"
        test ! -e "$archive-journal"
        printf "%s synthetic archive bytes=%s cgroup peak bytes=%s\n" \
            "$1" "$(stat -c %s "$archive")" "$(cat /sys/fs/cgroup/memory.peak)"
    ' -- "$venue" "$instrument"
    docker volume rm "$GLITCH_RECORDINGS_VOLUME" >/dev/null
done
trap - EXIT
