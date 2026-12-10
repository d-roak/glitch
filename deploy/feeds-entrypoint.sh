#!/bin/sh
set -eu

case "${GLITCH_FEEDS_MODE:?set GLITCH_FEEDS_MODE to mock or real}" in
    mock) set -- --mock ;;
    real) set -- ;;
    *) echo 'GLITCH_FEEDS_MODE must be mock or real' >&2; exit 64 ;;
esac
: "${GLITCH_FEEDS_HOST:?set GLITCH_FEEDS_HOST to the reverse-proxy DNS name}"

if [ -d /run/glitch-runner ]; then
    export GLITCH_BACKTEST_PYTHON=/usr/local/bin/python3
fi
archive="/var/lib/glitch/$GLITCH_FEEDS_MODE"
if [ "$GLITCH_FEEDS_MODE" = real ]; then
    export GLITCH_COINBASE_PACING_DIR="$archive/.pacing"
fi
exec nice -n 10 glitch-feeds serve /opt/glitch/data-feeds.toml "$archive" \
    "$archive/jobs.sqlite3" 0.0.0.0:8080 --allow-wildcard \
    --proxy-token-file /run/secrets/feeds-proxy-token \
    --allowed-host "$GLITCH_FEEDS_HOST" --web-dir /opt/glitch/web "$@"
