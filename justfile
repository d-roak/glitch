verify: verify-py verify-rs verify-binding-wheel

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

parity:
    @echo "Parity fixtures are pending. This recipe runs no parity checks."
