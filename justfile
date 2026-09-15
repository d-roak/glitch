verify:
    uv sync --locked
    uv run ruff format --check .
    uv run ruff check .
    uv run mypy
    uv run pytest
    uv build

audit:
    uv run pip-audit
