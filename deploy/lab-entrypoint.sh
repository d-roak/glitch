#!/bin/sh
set -eu

: "${GLITCH_LAB_HOST:?set GLITCH_LAB_HOST to the reverse-proxy DNS name}"

exec glitch-lab serve /var/lib/glitch-lab/registry.sqlite3 --bind 0.0.0.0:8080 \
    --proxy-host "$GLITCH_LAB_HOST" --proxy-token-file /run/secrets/lab-proxy-token \
    --web-dir /opt/glitch/web
