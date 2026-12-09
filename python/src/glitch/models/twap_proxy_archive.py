"""Local append-only archive for the chronological proxy replay."""

import json
from collections.abc import Callable, Sequence
from dataclasses import asdict
from decimal import Decimal
from pathlib import Path

from glitch._native import finish_proxy_archive, start_proxy_archive
from glitch.models.twap_proxy import ProxyDeclaration, ProxyReport, replay_proxy
from glitch.models.volatility import MinuteClose


def archive_proxy_replay(run: Path, declaration: ProxyDeclaration, closes: Sequence[MinuteClose]) -> ProxyReport:
    """Reserve a new run directory, publish its declaration, and retain the result."""
    return _archive(run, asdict(declaration), lambda: replay_proxy(declaration, closes))


def _archive(run: Path, declaration: dict[str, object], evaluate: Callable[[], ProxyReport]) -> ProxyReport:
    start_proxy_archive(run, _json_bytes(declaration))
    try:
        report = evaluate()
    except ValueError as exc:
        finish_proxy_archive(run, _json_bytes({"status": "rejected", "error": str(exc)}))
        raise
    finish_proxy_archive(run, _json_bytes({"status": "completed", "report": asdict(report)}))
    return report


def _decimal_text(value: object) -> str:
    if isinstance(value, Decimal):
        return str(value)
    raise TypeError(f"Unsupported archive field type: {type(value).__name__}")


def _json_bytes(payload: dict[str, object]) -> bytes:
    text = json.dumps(payload, default=_decimal_text, allow_nan=False, sort_keys=True, indent=2)
    return (text + "\n").encode("utf-8")
