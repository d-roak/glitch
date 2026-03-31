#!/usr/bin/env bash
# Install the Polymarket accumulation systemd timer for the current user.
#
# Usage:
#   ./infra/scripts/setup-polymarket-cron.sh [--binary-path <path>]
#
# Options:
#   --binary-path <path>   Path to the compiled accumulate binary.
#                          Defaults to: $HOME/.cargo/bin/accumulate
#
# The timer runs the accumulate binary daily at 02:00 UTC using a user-level
# systemd timer (no root required). Set GLITCH_DATA_DIR in
# ~/.config/glitch/env to control where candle data is stored.
set -euo pipefail

BINARY_PATH="${HOME}/.cargo/bin/accumulate"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --binary-path)
      BINARY_PATH="$2"
      shift 2
      ;;
    -h|--help)
      grep '^#' "$0" | sed 's/^# \?//'
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
SYSTEMD_USER_DIR="${HOME}/.config/systemd/user"

# ── Prerequisites ────────────────────────────────────────────────────────────

if [[ ! -f "${BINARY_PATH}" ]]; then
  echo "Binary not found at ${BINARY_PATH}."
  echo "Build it first:"
  echo "  cargo build --release -p glitch-data-polymarket --bin accumulate"
  echo "  cp target/release/accumulate ${BINARY_PATH}"
  exit 1
fi

if ! command -v systemctl &>/dev/null; then
  echo "systemctl not found. For non-systemd systems, add a crontab entry:" >&2
  echo "  0 2 * * * ${BINARY_PATH} --fidelity 1440 >> ~/.local/share/glitch/polymarket/accumulate.log 2>&1" >&2
  exit 1
fi

# ── Install unit files ───────────────────────────────────────────────────────

mkdir -p "${SYSTEMD_USER_DIR}"

# Substitute the actual binary path into the service file
sed "s|%h/.cargo/bin/accumulate|${BINARY_PATH}|g" \
  "${REPO_ROOT}/infra/systemd/glitch-polymarket-accumulate.service" \
  > "${SYSTEMD_USER_DIR}/glitch-polymarket-accumulate.service"

cp "${REPO_ROOT}/infra/systemd/glitch-polymarket-accumulate.timer" \
   "${SYSTEMD_USER_DIR}/glitch-polymarket-accumulate.timer"

# ── Enable and start ─────────────────────────────────────────────────────────

systemctl --user daemon-reload
systemctl --user enable --now glitch-polymarket-accumulate.timer

echo ""
echo "Timer installed and active."
echo ""
echo "Useful commands:"
echo "  systemctl --user list-timers glitch-polymarket-accumulate.timer"
echo "  systemctl --user status glitch-polymarket-accumulate.service"
echo "  journalctl --user -u glitch-polymarket-accumulate.service -f"
echo ""
echo "To run manually:"
echo "  systemctl --user start glitch-polymarket-accumulate.service"
echo ""
echo "Data directory: \${GLITCH_DATA_DIR:-~/.local/share/glitch/polymarket}"
