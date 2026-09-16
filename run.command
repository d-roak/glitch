#!/bin/sh
set -eu
cd "$(dirname "$0")"
just verify
uv run glitch wallet-status
if [ -f reports/rwa-v2/declaration.json ]; then
    uv run glitch screen-rwa --output reports/rwa-v2 --resume
else
    uv run glitch screen-rwa --output reports/rwa-v2
fi
