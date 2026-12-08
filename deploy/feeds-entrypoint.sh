#!/bin/sh
set -eu

case "${GLITCH_FEEDS_MODE:?set GLITCH_FEEDS_MODE to mock or real}" in
    mock) set -- --mock ;;
    real) set -- ;;
    *) echo 'GLITCH_FEEDS_MODE must be mock or real' >&2; exit 64 ;;
esac
: "${GLITCH_FEEDS_HOST:?set GLITCH_FEEDS_HOST to the reverse-proxy DNS name}"

# This image never launches strategy code. Backtests fail closed until there is
# a separate container runner with a job-scoped input/result transport.
unset GLITCH_BACKTEST_PYTHON
archive="/var/lib/glitch/$GLITCH_FEEDS_MODE"
exec nice -n 10 glitch-feeds serve /opt/glitch/data-feeds.toml "$archive" \
    "$archive/jobs.sqlite3" 0.0.0.0:8080 --allow-wildcard \
    --proxy-token-file /run/secrets/feeds-proxy-token \
    --allowed-host "$GLITCH_FEEDS_HOST" --web-dir /opt/glitch/web "$@"
