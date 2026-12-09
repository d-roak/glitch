"""Local append-only archive for the chronological proxy replay."""

import json
from collections.abc import Sequence
from dataclasses import asdict
from decimal import Decimal
from os import fsync, link
from pathlib import Path
from tempfile import NamedTemporaryFile

from glitch.models.twap_proxy import ProxyDeclaration, ProxyReport, replay_proxy
from glitch.models.volatility import MinuteClose


def archive_proxy_replay(run: Path, declaration: ProxyDeclaration, closes: Sequence[MinuteClose]) -> ProxyReport:
    """Reserve a new run directory, publish its declaration, and retain the result."""
    run.mkdir()
    _publish(run / "declaration.json", asdict(declaration))
    try:
        report = replay_proxy(declaration, closes)
    except ValueError as exc:
        _publish(run / "result.json", {"status": "rejected", "error": str(exc)})
        raise
    _publish(run / "result.json", {"status": "completed", "report": asdict(report)})
    return report


def _decimal_text(value: object) -> str:
    if isinstance(value, Decimal):
        return str(value)
    raise TypeError(f"Unsupported archive field type: {type(value).__name__}")


def _publish(path: Path, payload: dict[str, object]) -> None:
    # Publish only a complete file and fail if its destination already exists.
    with NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete_on_close=False) as pending:
        json.dump(payload, pending, default=_decimal_text, allow_nan=False, sort_keys=True, indent=2)
        pending.write("\n")
        pending.flush()
        fsync(pending.fileno())
        pending.close()
        link(pending.name, path)
