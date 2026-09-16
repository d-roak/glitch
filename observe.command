#!/bin/sh
set -eu
cd "$(dirname "$0")"
uv sync --locked
uv run glitch observe --output reports/prospective-003
