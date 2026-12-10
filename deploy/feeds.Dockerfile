FROM docker.io/library/python:3.12-slim-bookworm@sha256:44cf1793efa7c7a476bb0f2cff81443f4a072c90c1cb127e2924933daa3e8c64 AS python-runtime

FROM docker.io/library/rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS rust-source
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY config/companies.toml config/live-sources.toml ./config/
COPY python/src/glitch/techniques/breakout.py python/src/glitch/techniques/funding.py ./python/src/glitch/techniques/
FROM rust-source AS feeds-binary
RUN cargo build --locked --release -p glitch-feeds

FROM feeds-binary AS feeds-build

COPY --from=python-runtime /usr/local /usr/local
COPY python ./python
RUN python3 -m pip install --no-cache-dir maturin==1.16.0 \
    && cd python && maturin build --locked --release --interpreter /usr/local/bin/python3 --out /wheel

FROM rust-source AS lab-build
RUN cargo build --locked --release -p glitch-lab --bin glitch-lab \
    && target/release/glitch-lab seed-mock /mock

FROM docker.io/library/node:24.22.3-bookworm@sha256:49f7adaf9f1574bc45c20ea317139b39a59d7e758d0e93745e112fd85cb42623 AS web-build
WORKDIR /src/web
# The dashboard is the glitch-web repository, passed as the named build context "web"
# (compose sets it from GLITCH_WEB_DIR, default ../glitch-web).
COPY --from=web package.json pnpm-lock.yaml ./
RUN npm install --global pnpm@12.26.0 \
    && pnpm install --frozen-lockfile --ignore-scripts
COPY --from=web . ./
RUN pnpm run build
COPY AGENTS.md Cargo.toml compose.yaml justfile rust-toolchain.toml /src/
COPY crates /src/crates
COPY config /src/config
COPY deploy /src/deploy
COPY docs /src/docs
COPY python /src/python
COPY .github/docs-content.json /src/.github/docs-content.json
COPY .github/workflows/ci.yml /src/.github/workflows/ci.yml
RUN --network=none GLITCH_CORE_DIR=/src pnpm run docs:build

FROM docker.io/library/debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

FROM runtime AS recordings-import
COPY --from=feeds-binary /src/target/release/glitch-feeds /usr/local/bin/
COPY config/live-sources.toml /opt/glitch/live-sources.toml
COPY --chmod=0555 deploy/recordings-import.sh /usr/local/bin/recordings-import
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/recordings-import"]

FROM runtime AS lab
RUN install -d -o 10001 -g 10001 -m 0750 /var/lib/glitch-lab \
    && touch /var/lib/glitch-lab/.volume-init
COPY --from=lab-build /src/target/release/glitch-lab /usr/local/bin/
COPY --chown=10001:10001 --from=lab-build /mock /opt/glitch/mock-lab
COPY --from=web-build /src/web/dist /opt/glitch/web
COPY --chmod=0555 deploy/lab-entrypoint.sh /usr/local/bin/lab-entrypoint
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/lab-entrypoint"]

FROM python-runtime AS feeds
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl procps unzip \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 -m 0750 /var/lib/glitch \
    && touch /var/lib/glitch/.volume-init \
    && install -d -o 10001 -g 10001 -m 0700 /run/glitch-runner \
    && touch /run/glitch-runner/.volume-init
RUN --mount=type=bind,from=feeds-build,source=/wheel,target=/wheel \
    python3 -m pip install --no-cache-dir --no-deps /wheel/*.whl
COPY --from=feeds-build /src/target/release/glitch-feeds /usr/local/bin/
COPY --from=web-build /src/web/dist /opt/glitch/web
COPY config/data-feeds.toml /opt/glitch/data-feeds.toml
COPY --chmod=0555 deploy/feeds-entrypoint.sh /usr/local/bin/feeds-entrypoint
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/feeds-entrypoint"]

FROM feeds-build AS feeds-test-build
COPY config/data-feeds.toml ./config/data-feeds.toml
RUN cargo test --locked --release -p glitch-feeds --bin glitch-feeds --no-run --message-format=json-render-diagnostics > /tmp/feeds-tests.json \
    && python3 -c 'import json,shutil; artifacts = map(json.loads, open("/tmp/feeds-tests.json")); binary = next(a["executable"] for a in artifacts if a.get("executable") and a["target"]["name"] == "glitch-feeds" and a["profile"]["test"]); shutil.copy2(binary, "/tmp/glitch-feeds-tests")'

FROM feeds AS feeds-test
COPY --from=feeds-test-build /tmp/glitch-feeds-tests /usr/local/bin/glitch-feeds-tests

FROM feeds AS default
