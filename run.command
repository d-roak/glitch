#!/bin/sh
set -eu
cd "$(dirname "$0")"
just verify
exec cargo run --locked -p glitch-cli -- strategies
