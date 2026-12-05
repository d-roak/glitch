from __future__ import annotations

import re
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parent.parent


def test_ci_contains_every_local_python_verification_command() -> None:
    local = (ROOT / "justfile").read_text().split("\nverify-py:\n", 1)[1].split("\nverify-rs:", 1)[0]
    commands = [line.strip() for line in local.splitlines() if line.strip()]
    workflow = (ROOT / ".github/workflows/ci.yml").read_text()
    lines = {line.strip() for line in workflow.splitlines()}
    assert all(command in lines for command in commands)
    assert "run: uv run pip-audit" in lines


def test_ci_pins_actions_and_does_not_request_write_permissions() -> None:
    workflow = (ROOT / ".github/workflows/ci.yml").read_text()
    actions = re.findall(r"uses: ([^\s]+)", workflow)
    assert actions and all(re.fullmatch(r"[\w-]+/[\w-]+@[0-9a-f]{40}", action) for action in actions)
    assert "contents: read" in workflow and "persist-credentials: false" in workflow
    assert ": write" not in workflow and "secrets." not in workflow


def test_documentation_local_links_exist() -> None:
    broken = []
    for source in [ROOT / "README.md", ROOT / "AGENTS.md", *sorted((ROOT / "docs").rglob("*.md"))]:
        for target in re.findall(r"\[[^\]]*\]\(([^\s)]+)\)", source.read_text()):
            parsed = urlsplit(target)
            if parsed.scheme or parsed.netloc or not parsed.path:
                continue
            if not (source.parent / unquote(parsed.path)).exists():
                broken.append(f"{source.relative_to(ROOT)} -> {target}")
    assert broken == []


def test_environment_example_contains_only_consumed_empty_credentials() -> None:
    entries = [line for line in (ROOT / ".env.example").read_text().splitlines() if line and not line.startswith("#")]
    assert entries == [
        "HYPERLIQUID_PRIVATE_KEY=",
        "POLYMARKET_PRIVATE_KEY=",
        "POLYMARKET_WALLET_ADDRESS=",
        "POLYMARKET_API_KEY=",
        "POLYMARKET_API_SECRET=",
        "POLYMARKET_API_PASSPHRASE=",
    ]
