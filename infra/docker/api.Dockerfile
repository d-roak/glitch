# syntax=docker/dockerfile:1.7
#
# Multi-stage build for the Rust API gateway (`glitch-api`).
#
# Scope: this image builds ONLY `glitch-api` and its two workspace
# deps (`glitch-core`, `glitch-risk`). The repo's full workspace
# references private submodules that aren't in the build context, so
# we override `Cargo.toml` with `infra/docker/Cargo.api.toml` — a
# minimal workspace listing only what the API needs.
#
# Stages:
#   chef    → installs the rust toolchain + cargo-chef
#   planner → computes the dependency recipe
#   builder → cooks deps from the recipe, then compiles the binary
#   runtime → minimal Debian + ca-certificates/libssl3 for `reqwest`
#
# Build from the **repo root**:
#   docker build -f infra/docker/api.Dockerfile -t glitch-api .

# Base Rust image only provides the rustup bootstrap — the actual
# compiler channel is driven by /app/rust-toolchain.toml at the repo
# root, so this version just needs to be ≥ the pinned channel.
ARG RUST_VERSION=1.93
ARG DEBIAN_VERSION=bookworm
ARG CARGO_CHEF_VERSION=0.1.77

FROM rust:${RUST_VERSION}-${DEBIAN_VERSION} AS chef
ARG CARGO_CHEF_VERSION
RUN cargo install cargo-chef --version ${CARGO_CHEF_VERSION} --locked
WORKDIR /app
# Pre-install the channel pinned in rust-toolchain.toml so the cook +
# build steps don't pay the rustup install cost on every cache miss.
COPY rust-toolchain.toml ./
RUN rustup show

FROM chef AS planner
# Override the workspace manifest with the API-only one, then copy
# only the three crates the API actually compiles.
COPY infra/docker/Cargo.api.toml Cargo.toml
COPY libs/core ./libs/core
COPY risk      ./risk
COPY api       ./api
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
COPY infra/docker/Cargo.api.toml Cargo.toml
# Cook dependencies (compiled into ~/.cargo and target/) without the
# real sources, so this layer is cached across source-only edits.
RUN cargo chef cook --release --recipe-path recipe.json --bin glitch-api
COPY libs/core ./libs/core
COPY risk      ./risk
COPY api       ./api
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
