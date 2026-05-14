# syntax=docker/dockerfile:1.7
#
# Multi-stage build for the Next.js public webapp.
#
# `next.config.ts` sets `output: "standalone"` so the runtime image only
# needs the standalone server bundle + the static assets + public/.
#
# Build from the **repo root**:
#   docker build -f infra/docker/webapp.Dockerfile -t glitch-webapp .

# Node base image must satisfy the pnpm version pinned in the root
# package.json (`packageManager` field) — corepack reads that pin and
# refuses to run on an older Node.
ARG NODE_VERSION=22-alpine

# ── Stage 1: install deps with pnpm using the repo's lockfile ─────────────
FROM node:${NODE_VERSION} AS deps
RUN corepack enable
WORKDIR /repo

# Copy only what's needed to resolve dependencies first — this layer is
# cached as long as the lockfile and package manifests don't change.
# The root package.json provides corepack with the pinned pnpm version.
COPY package.json pnpm-workspace.yaml pnpm-lock.yaml ./
COPY webapp/package.json webapp/package.json
RUN --mount=type=cache,id=pnpm-store,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile --filter ./webapp...

# ── Stage 2: build the Next.js standalone bundle ──────────────────────────
FROM node:${NODE_VERSION} AS builder
RUN corepack enable
WORKDIR /repo
COPY --from=deps /repo/node_modules ./node_modules
COPY --from=deps /repo/webapp/node_modules ./webapp/node_modules
COPY package.json pnpm-workspace.yaml pnpm-lock.yaml ./
COPY webapp ./webapp
# The webapp regenerates its typed API client from the spec at build time.
# Copy the spec so `gen:api` (if invoked) and direct imports both work.
COPY docs/api/openapi.yaml ./docs/api/openapi.yaml
ENV NEXT_TELEMETRY_DISABLED=1
RUN pnpm --filter ./webapp build

# ── Stage 3: minimal runtime ─────────────────────────────────────────────
FROM node:${NODE_VERSION} AS runtime
WORKDIR /app
ENV NODE_ENV=production \
    NEXT_TELEMETRY_DISABLED=1 \
    PORT=3000 \
    HOSTNAME=0.0.0.0
RUN addgroup --system --gid 1001 glitch \
 && adduser  --system --uid 1001 --ingroup glitch glitch

# Next.js standalone output bakes the server entrypoint at .next/standalone.
# `static/` and `public/` are referenced at runtime but live outside the
# standalone tree, so we copy them in alongside.
COPY --from=builder --chown=glitch:glitch /repo/webapp/.next/standalone ./
COPY --from=builder --chown=glitch:glitch /repo/webapp/.next/static ./webapp/.next/static
COPY --from=builder --chown=glitch:glitch /repo/webapp/public ./webapp/public

USER glitch
EXPOSE 3000
CMD ["node", "webapp/server.js"]
