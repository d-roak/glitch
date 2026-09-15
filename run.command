#!/bin/sh
set -eu
cd "$(dirname "$0")"
uv sync --locked
uv run glitch wallet-status
if [ -f reports/rwa-initial/declaration.json ]; then
    uv run glitch screen-rwa --output reports/rwa-initial --resume
else
    uv run glitch screen-rwa --output reports/rwa-initial
fi
