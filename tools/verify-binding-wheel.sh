#!/usr/bin/env bash
set -euo pipefail

wheel_dir=$(mktemp -d)
trap 'rm -rf -- "$wheel_dir"' EXIT

# Check the editable workspace install before replacing it with the distributable.
uv run --no-sync python -c 'import glitch; assert glitch._native.ping() == "pong"'
uv build --package glitch --out-dir "$wheel_dir"
python=$(uv run --no-sync python -c 'import sys; print(sys.executable)')
uv pip install --python "$python" --reinstall --no-deps "$wheel_dir"/glitch-*-cp312-abi3-*.whl
uv run --no-sync pytest python/ tools/tests/historical_lab_repairs_test.py
