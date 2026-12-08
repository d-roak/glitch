FROM docker.io/library/rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS rust-source
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY python/src/glitch/techniques/breakout.py python/src/glitch/techniques/funding.py ./python/src/glitch/techniques/
FROM rust-source AS feeds-build
RUN cargo build --locked --release -p glitch-feeds

FROM rust-source AS lab-build
RUN cargo build --locked --release -p glitch-lab --bin glitch-lab \
    && target/release/glitch-lab seed-mock /mock

FROM docker.io/library/node:24.22.3-bookworm@sha256:49f7adaf9f1574bc45c20ea317139b39a59d7e758d0e93745e112fd85cb42623 AS web-build
WORKDIR /src
COPY web/package.json web/pnpm-lock.yaml ./
RUN npm install --global pnpm@12.26.0 \
    && pnpm install --frozen-lockfile --ignore-scripts
COPY web ./
RUN pnpm run build

FROM docker.io/library/debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

FROM runtime AS lab
RUN install -d -o 10001 -g 10001 -m 0750 /var/lib/glitch-lab \
    && touch /var/lib/glitch-lab/.volume-init
COPY --from=lab-build /src/target/release/glitch-lab /usr/local/bin/
COPY --chown=10001:10001 --from=lab-build /mock /opt/glitch/mock-lab
COPY --from=web-build /src/dist /opt/glitch/web
COPY --chmod=0555 deploy/lab-entrypoint.sh /usr/local/bin/lab-entrypoint
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/lab-entrypoint"]

FROM runtime AS feeds
RUN apt-get update \
    && apt-get install -y --no-install-recommends procps python3 unzip \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 -m 0750 /var/lib/glitch \
    && touch /var/lib/glitch/.volume-init
COPY --from=feeds-build /src/target/release/glitch-feeds /usr/local/bin/
COPY --from=web-build /src/dist /opt/glitch/web
COPY config/data-feeds.toml /opt/glitch/data-feeds.toml
COPY --chmod=0555 deploy/feeds-entrypoint.sh /usr/local/bin/feeds-entrypoint
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/feeds-entrypoint"]
