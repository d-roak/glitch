verify: verify-py verify-rs parity-verify verify-binding-wheel verify-polymarket

verify-py:
    uv sync --locked
    uv run ruff format --check .
    uv run ruff check .
    uv run mypy
    uv run pytest
    uv build

verify-rs:
    cargo fmt --all --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo nextest run --locked --offline --workspace --no-tests=pass
    cargo test --locked --offline --workspace --doc
    cargo deny check

verify-binding-wheel:
    ./tools/verify-binding-wheel.sh

audit:
    uv run pip-audit
    cargo audit

parity-manifest := "crates/glitch-parity/Cargo.toml"

parity-verify:
    cargo fmt --manifest-path {{parity-manifest}} --check
    CARGO_TARGET_DIR="$PWD/target" cargo clippy --locked --manifest-path {{parity-manifest}} --all-targets -- -D warnings
    CARGO_TARGET_DIR="$PWD/target" cargo nextest run --locked --manifest-path {{parity-manifest}} --offline -p glitch-parity
    cargo deny --locked --manifest-path {{parity-manifest}} check
    python3 -m tools.parity.check

parity:
    mkdir -p target/parity
    python3 -m tools.parity.gen polymarket > target/parity/generated.jsonl
    CARGO_TARGET_DIR="$PWD/target" GLITCH_PARITY_VECTORS="$PWD/target/parity/generated.jsonl" cargo nextest run --locked --manifest-path {{parity-manifest}} --offline -p glitch-parity --run-ignored only
    python3 -m tools.parity.check --large target/parity/generated.jsonl

parity-mutation:
    python3 -m tools.parity.check --mutation

verify-polymarket:
    uv run --offline python -m tools.polymarket_parity

# Compare against the owner's local cache; use a new output directory per run.
parity-real cache output:
    uv run --offline --locked python -m quant.lab_batch docs/lab/worked-example.toml "{{cache}}" "{{output}}"
