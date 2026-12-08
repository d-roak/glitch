#!/bin/sh
set -eu

case "${GLITCH_LAB_MODE:?set GLITCH_LAB_MODE to mock or real}" in
    mock) snapshot=/opt/glitch/mock-lab ;;
    real) snapshot=/var/lib/glitch-lab/registry.sqlite3 ;;
    *) echo 'GLITCH_LAB_MODE must be mock or real' >&2; exit 64 ;;
esac
: "${GLITCH_LAB_HOST:?set GLITCH_LAB_HOST to the reverse-proxy DNS name}"

exec glitch-lab serve "$snapshot" --bind 0.0.0.0:8080 \
    --proxy-host "$GLITCH_LAB_HOST" --proxy-token-file /run/secrets/lab-proxy-token \
    --web-dir /opt/glitch/web
