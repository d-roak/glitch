verify: verify-py verify-rs parity-verify verify-binding-wheel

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

parity-verify:
    python3 -m tools.parity.check

parity:
    mkdir -p target/parity
    python3 -m tools.parity.gen polymarket > target/parity/generated.jsonl
    GLITCH_PARITY_VECTORS="$PWD/target/parity/generated.jsonl" cargo nextest run --locked --offline -p glitch-parity --run-ignored only
    python3 -m tools.parity.check --large target/parity/generated.jsonl

parity-mutation:
    python3 -m tools.parity.check --mutation
