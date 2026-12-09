"""Replay a predeclared same-close diagnostic from a local minute-close file."""

import argparse
import csv
import json
import re
import sys
from collections.abc import Sequence
from dataclasses import asdict, dataclass
from decimal import Decimal, InvalidOperation
from hashlib import sha256
from io import StringIO
from pathlib import Path

from glitch.models.twap_proxy import RECIPE_ID, ProxyDeclaration, replay_proxy
from glitch.models.twap_proxy_archive import _archive
from glitch.models.volatility import Asset, MinuteClose, Source

_FIELDS = {
    "asset",
    "source",
    "first_close_ms",
    "last_close_ms",
    "gap_tolerance",
    "recipe_id",
    "input_sha256",
    "source_reference",
}


@dataclass(frozen=True)
class _Study:
    declaration: ProxyDeclaration
    input_sha256: str
    source_reference: str


def _unique_fields(pairs: list[tuple[str, object]]) -> dict[str, object]:
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("Declaration contains duplicate fields")
    return fields


def _study(path: Path) -> _Study:
    payload = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique_fields)
    if not isinstance(payload, dict) or payload.keys() != _FIELDS:
        raise ValueError("Declaration must contain exactly the documented fields")
    if payload["recipe_id"] != RECIPE_ID:
        raise ValueError(f"Declaration requires recipe {RECIPE_ID}")
    asset, source = payload["asset"], payload["source"]
    first, last = payload["first_close_ms"], payload["last_close_ms"]
    reference, digest = payload["source_reference"], payload["input_sha256"]
    if not isinstance(asset, str) or not isinstance(source, str):
        raise ValueError("Asset and source must be strings")
    if type(first) is not int or type(last) is not int:
        raise ValueError("Close timestamps must be JSON integers")
    if not isinstance(reference, str) or not reference.strip():
        raise ValueError("Declaration requires a source reference")
    if not isinstance(digest, str) or re.fullmatch(r"[a-f0-9]{64}", digest) is None:
        raise ValueError("Declaration requires a lowercase SHA-256 digest")
    declaration = ProxyDeclaration(Asset(asset), Source(source), first, last, _decimal_text(payload["gap_tolerance"]))
    return _Study(declaration, digest, reference)


def _decimal_text(value: object) -> Decimal:
    if not isinstance(value, str) or re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", value) is None:
        raise ValueError("Expected fixed-point decimal text")
    try:
        return Decimal(value)
    except InvalidOperation as error:
        raise ValueError("Invalid decimal text") from error


def _closes(path: Path, expected_digest: str) -> list[MinuteClose]:
    try:
        raw = path.read_bytes()
    except OSError as error:
        raise ValueError(f"Cannot read minute-close CSV ({error.strerror})") from error
    if sha256(raw).hexdigest() != expected_digest:
        raise ValueError("Minute-close CSV SHA-256 does not match the declaration")

    rows = csv.reader(StringIO(raw.decode("ascii"), newline=""), strict=True)
    closes = []
    try:
        if next(rows, None) != ["as_of_ms", "price"]:
            raise ValueError("Minute-close CSV header must be as_of_ms,price")
        for row in rows:
            try:
                if len(row) != 2 or re.fullmatch(r"[0-9]+", row[0]) is None:
                    raise ValueError("Expected a UTC millisecond integer and price")
                closes.append(MinuteClose(int(row[0]), _decimal_text(row[1])))
            except ValueError as error:
                raise ValueError(f"Minute-close CSV line {rows.line_num}: {error}") from error
    except csv.Error as error:
        raise ValueError(f"Invalid minute-close CSV at line {rows.line_num}: {error}") from error
    return closes


def main(arguments: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("declaration", type=Path, help="frozen study declaration JSON")
    parser.add_argument("closes", type=Path, help="local completed minute-close CSV")
    parser.add_argument("run", type=Path, help="new run directory under an existing parent")
    args = parser.parse_args(arguments)

    try:
        study = _study(args.declaration)
        payload = asdict(study.declaration)
        payload.update(input_sha256=study.input_sha256, source_reference=study.source_reference)
        report = _archive(
            args.run,
            payload,
            lambda: replay_proxy(study.declaration, _closes(args.closes, study.input_sha256)),
        )
    except (OSError, ValueError) as error:
        print(f"Proxy replay: {error}", file=sys.stderr)
        return 1
    print(f"Archived {len(report.rows)} exploratory diagnostic rows in {args.run}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
