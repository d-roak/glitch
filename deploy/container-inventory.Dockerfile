FROM docker.io/library/rust:1.100.1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
RUN cargo build --locked --release -p glitch-host

FROM docker.io/library/debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN install -d -o 10002 -g 10001 -m 0750 /run/glitch-docker
COPY --from=build /src/target/release/glitch-host /usr/local/bin/glitch-host
USER 10001:10001
EXPOSE 38740
HEALTHCHECK --interval=10s --timeout=3s CMD ["/usr/local/bin/glitch-host", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/glitch-host"]
