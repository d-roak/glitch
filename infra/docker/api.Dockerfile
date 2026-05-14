# syntax=docker/dockerfile:1.7
#
# Multi-stage build for the Rust API gateway (`glitch-api`).
#
# Stage 1 (chef + planner) caches workspace dependency graph via
# cargo-chef so source-only changes don't trigger a full rebuild.
#
# Stage 2 (builder) cooks deps from the recipe, then compiles the API
# binary in release mode.
#
# Stage 3 (runtime) is a slim Debian image with just `ca-certificates`
# and `libssl3` so `reqwest`'s native-tls works against
# api.getwaitlist.com out of the box.
#
# Build from the **repo root**:
#   docker build -f infra/docker/api.Dockerfile -t glitch-api .

ARG RUST_VERSION=1.85
ARG DEBIAN_VERSION=bookworm

FROM rust:${RUST_VERSION}-${DEBIAN_VERSION} AS chef
RUN cargo install cargo-chef --locked
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
# Cook dependencies (compiled into ~/.cargo and target/) without the real
# sources, so this layer is cached across source-only edits.
RUN cargo chef cook --release --recipe-path recipe.json --bin glitch-api
COPY . .
RUN cargo build --release --bin glitch-api \
 && strip target/release/glitch-api

FROM debian:${DEBIAN_VERSION}-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates libssl3 \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --system glitch \
 && useradd  --system --gid glitch --home-dir /nonexistent --shell /usr/sbin/nologin glitch
COPY --from=builder /app/target/release/glitch-api /usr/local/bin/glitch-api
USER glitch
EXPOSE 8080
ENV GLITCH_API_ADDR=0.0.0.0:8080 \
    RUST_LOG=info
ENTRYPOINT ["/usr/local/bin/glitch-api"]
