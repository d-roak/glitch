#!/bin/sh
set -eu
cd "$(dirname "$0")"
just verify
uv run glitch wallet-status
if [ -f reports/rwa-v3/declaration.json ]; then
    uv run glitch screen-rwa --output reports/rwa-v3 --resume
else
    uv run glitch screen-rwa --output reports/rwa-v3
fi
