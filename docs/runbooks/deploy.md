# Deploy — single-VPS Docker

This runbook covers a self-hosted Glitch deploy on one Linux VPS. Docker is
the **only** production runtime; local development still uses
`just api` / `just webapp` directly.

The stack is three containers on a private bridge network:

```
        ┌──────────┐    https://glitch.trading
   80 ──│          │──────────────────────────┐
  443 ──│  caddy   │  reverse proxy + TLS     │
        └────┬─────┘                          │
             │ /api/glitch/*                  │
             ├──────────────► api:8080  (glitch-api, Rust)
             │ everything else
             └──────────────► webapp:3000 (Next.js standalone)
```

Files involved (all under `infra/docker/`):

- `api.Dockerfile` — multi-stage Rust build with `cargo-chef`.
- `webapp.Dockerfile` — multi-stage Node build, Next.js standalone runtime.
- `Caddyfile` — reverse proxy with auto Let's Encrypt.
- `docker-compose.yml` — orchestrates `api`, `webapp`, `caddy`.
- `.env.example` — copy to `.env` and edit per deploy.

## Prerequisites

- A VPS running a recent Linux (Debian 12 / Ubuntu 22.04+ / Fedora) with
  ports `80` and `443` reachable from the public internet.
- DNS for your domain (`glitch.trading` by default) pointed at the VPS's
  public IP via an `A` record. Caddy will fetch a certificate
  automatically as long as the DNS resolves before the container starts.
- Docker Engine + the Compose v2 plugin:
  ```bash
  curl -fsSL https://get.docker.com | sh
  sudo systemctl enable --now docker
  sudo usermod -aG docker "$USER"   # log out / back in for the group
  ```

## First-time setup

Clone the repo on the VPS — including the submodules **isn't required**
for production; `strategies/` and `research/` are excluded from the build
context via `.dockerignore`.

```bash
git clone --filter=blob:none https://github.com/<owner>/glitch.git
cd glitch
just deploy-up                # bootstraps .env + builds + starts everything
```

`just deploy-up` calls `infra/docker/init-env.sh` first, which copies
`.env.example` to `.env` if it doesn't exist yet. **Every key is already
defaulted inside `docker-compose.yml`**, so the stack runs out of the box
with `GLITCH_DOMAIN=glitch.trading`. To override anything per-VPS, edit
`infra/docker/.env` (mostly: a different domain, or your ACME email):

```bash
$EDITOR infra/docker/.env
just deploy-up                # re-build + restart with the new values
```

Plain `docker compose` works too:

```bash
cd infra/docker
docker compose up -d --build
```

The first build takes 5–15 minutes (Rust release build + cargo-chef
warm-up). Subsequent builds are fast because both Dockerfiles cache deps
in a dedicated layer.

Verify:

```bash
docker compose ps                       # api/webapp/caddy → healthy/up
curl -fsS https://your-domain/api/glitch/health
curl -fsS https://your-domain/         | head        # webapp HTML
```

## Routine updates

```bash
cd glitch
git pull
cd infra/docker
docker compose up -d --build
```

`docker compose` reuses the cached layers; only changed packages
recompile. The webapp build is incremental at the Next.js level too.

## Environment variables

All overrides live in `infra/docker/.env`. The compose file reads them
and forwards into each container.

| Var | Service | Default | Notes |
|---|---|---|---|
| `GLITCH_DOMAIN` | caddy | _required_ | Public hostname. `localhost` works for smoke tests on the box. |
| `GLITCH_ACME_EMAIL` | caddy | _empty_ | Let's Encrypt contact. Optional. |
| `GLITCH_WAITLIST_ID` | api | `32819` | getwaitlist.com numeric id. |
| `GLITCH_WAITLIST_BASE_URL` | api | `https://api.getwaitlist.com` | Point at wiremock for tests. |
| `RUST_LOG` | api | `info` | E.g. `glitch_api=debug,info` for one module. |

The `webapp` container always reads the API at `http://api:8080` on the
internal docker network, so no env override is needed there.

## Logs

```bash
docker compose logs -f             # all services
docker compose logs -f api         # just the Rust gateway
docker compose logs -f caddy       # TLS / proxy
```

Caddy writes a JSON access log to stdout — pipe to your log shipper of
choice. The Rust API uses `tracing-subscriber`; configure with
`RUST_LOG`.

## Backups

State is intentionally minimal today:

- **Strategy + venue + portfolio data**: in-memory (`AppState`), seeded
  fresh on every restart. Nothing to back up — see backlog C2 for the
  SQLite migration that changes this.
- **Waitlist signups**: live on getwaitlist.com, not on the VPS. The API
  is a stateless proxy.
- **Caddy certificates** + ACME account: docker volume `caddy_data`.
  Back this up to avoid hammering Let's Encrypt's rate limits on
  re-issue:
  ```bash
  docker run --rm -v glitch_caddy_data:/data \
    -v "$PWD:/backup" alpine \
    tar czf /backup/caddy-data-$(date +%Y%m%d).tgz -C /data .
  ```

## TLS troubleshooting

If Caddy can't issue a cert, the most common causes are:

1. **DNS not resolving** — confirm `dig +short your-domain` returns the
   VPS IP.
2. **Port 80 blocked** — Let's Encrypt uses the HTTP-01 challenge over
   port 80 by default. Open it: `ufw allow 80,443/tcp`.
3. **Rate-limited** — back off, restore the `caddy_data` volume if you
   have a backup, or switch to staging certs temporarily by adding
   `acme_ca https://acme-staging-v02.api.letsencrypt.org/directory` at
   the top of the Caddyfile.

Inspect Caddy's TLS state:

```bash
docker compose exec caddy caddy list-certificates
docker compose logs caddy | grep -i "obtained certificate\|error"
```

## Smoke tests after a deploy

```bash
DOMAIN=https://your-domain

# Health
curl -fsS "$DOMAIN/api/glitch/health"

# Waitlist (real signup against getwaitlist.com)
curl -fsS -X POST "$DOMAIN/api/glitch/v1/waitlist" \
  -H 'content-type: application/json' \
  -d '{"email":"smoke+'"$(date +%s)"'@yourdomain.tld","source":"deploy-probe"}'

# Leaderboard (returns inactive until the feature is enabled in getwaitlist)
curl -fsS "$DOMAIN/api/glitch/v1/waitlist/leaderboard"

# Landing page
curl -fsS "$DOMAIN/" | grep -o 'glitch · v0.1.0'
```

Delete the smoke-test signup from the getwaitlist dashboard so it
doesn't pollute production data.

## Tearing it down

```bash
cd glitch/infra/docker
docker compose down            # stops + removes containers
docker compose down -v         # also drops caddy_data — TLS state is gone
```

## What's not in this runbook (yet)

- Multi-VPS / load-balanced deploys — single-host only for now.
- Persistent strategy storage — see backlog item **C2** for the SQLite
  migration the dashboard needs to survive restarts.
- Polymarket data cron — runs under `systemd` (see `infra/systemd/`),
  not Docker, because it's an internal-only service today.
- Database backups — there's no database yet.
