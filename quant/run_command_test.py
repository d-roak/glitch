from __future__ import annotations

import os
import subprocess
from pathlib import Path

import pytest


@pytest.mark.parametrize("verify_exit", [0, 1])
@pytest.mark.parametrize("resume", [False, True])
def test_launcher_verifies_before_public_requests_and_stops_on_failure(
    tmp_path: Path, verify_exit: int, resume: bool
) -> None:
    script = tmp_path / "run.command"
    script.write_bytes((Path(__file__).resolve().parents[1] / "run.command").read_bytes())
    historical = tmp_path / "reports" / "rwa-v2" / "declaration.json"
    historical.parent.mkdir(parents=True)
    historical.write_text('{"report_schema_version": 2}\n')
    if resume:
        reports = tmp_path / "reports" / "rwa-v3"
        reports.mkdir(parents=True)
        (reports / "declaration.json").write_text("{}")
    commands = tmp_path / "bin"
    commands.mkdir()
    for name in ("uv", "just"):
        stub = commands / name
        stub.write_text(
            f'#!/bin/sh\nprintf "{name} %s\\n" "$*" >> "$CALL_LOG"\n'
            + ('exit "$VERIFY_EXIT"\n' if name == "just" else "")
        )
        stub.chmod(0o700)
    log = tmp_path / "calls.log"
    result = subprocess.run(
        ["/bin/sh", str(script)],
        env={**os.environ, "PATH": f"{commands}:/usr/bin:/bin", "CALL_LOG": str(log), "VERIFY_EXIT": str(verify_exit)},
        capture_output=True,
        text=True,
        check=False,
    )
    calls = log.read_text().splitlines()
    assert historical.read_text() == '{"report_schema_version": 2}\n'
    assert calls[0] == "just verify"
    if verify_exit:
        assert result.returncode != 0 and calls == ["just verify"]
    else:
        assert result.returncode == 0
        assert calls[1:] == [
            "uv run glitch wallet-status",
            "uv run glitch screen-rwa --output reports/rwa-v3" + (" --resume" if resume else ""),
        ]


def test_observation_launcher_preserves_pre_accounting_fix_study(tmp_path: Path) -> None:
    script = tmp_path / "observe.command"
    script.write_bytes((Path(__file__).resolve().parents[1] / "observe.command").read_bytes())
    historical = tmp_path / "reports" / "prospective-003" / "declaration.json"
    historical.parent.mkdir(parents=True)
    historical.write_text('{"code_sha256": "original"}\n')
    commands = tmp_path / "bin"
    commands.mkdir()
    stub = commands / "uv"
    stub.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$CALL_LOG"\n')
    stub.chmod(0o700)
    log = tmp_path / "calls.log"
    result = subprocess.run(
        ["/bin/sh", str(script)],
        env={**os.environ, "PATH": f"{commands}:/usr/bin:/bin", "CALL_LOG": str(log)},
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0
    assert log.read_text().splitlines() == [
        "sync --locked",
        "run glitch observe --output reports/prospective-004",
    ]
    assert historical.read_text() == '{"code_sha256": "original"}\n'
