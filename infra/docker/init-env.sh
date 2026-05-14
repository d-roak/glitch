#!/bin/sh
# Bootstrap infra/docker/.env from .env.example on first run.
#
# Idempotent — if .env already exists, we leave it alone. Safe to run
# from `just deploy-env` or directly.
set -eu

cd "$(dirname "$0")"

if [ -f .env ]; then
  echo ".env already exists — leaving it alone."
  exit 0
fi

if [ ! -f .env.example ]; then
  echo "infra/docker/.env.example is missing — cannot bootstrap." >&2
  exit 1
fi

cp .env.example .env
echo "wrote .env from .env.example"
echo
echo "Defaults are baked into docker-compose.yml, so 'docker compose up'"
echo "will run without further changes. Edit .env to override per VPS:"
echo "  - GLITCH_DOMAIN      (public hostname; required for real TLS)"
echo "  - GLITCH_ACME_EMAIL  (Let's Encrypt renewal notices)"
echo "  - GLITCH_WAITLIST_ID (override waitlist on getwaitlist.com)"
