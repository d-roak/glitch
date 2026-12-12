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

from glitch.models.twap_proxy import RECIPE_IDS, ProxyDeclaration, replay_proxy
from glitch.models.twap_proxy_archive import _archive
from glitch.models.volatility import MINUTE_MS, Asset, MinuteClose, Source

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
_SNAPSHOT = "hyperliquid_candle_snapshot_1m"
_SNAPSHOT_FIELDS = {"input_format", "retrieved_at_ms"}
_CANDLE_FIELDS = {"t", "T", "s", "i", "o", "h", "l", "c", "v", "n"}


@dataclass(frozen=True)
class _Study:
    declaration: ProxyDeclaration
    input_sha256: str
    source_reference: str
    retrieved_at_ms: int | None


def _unique_fields(pairs: list[tuple[str, object]]) -> dict[str, object]:
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("JSON contains duplicate fields")
    return fields


def _study(path: Path) -> _Study:
    payload = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique_fields)
    if not isinstance(payload, dict) or payload.keys() not in (_FIELDS, _FIELDS | _SNAPSHOT_FIELDS):
        raise ValueError("Declaration must contain exactly the documented fields")
    recipe_id = payload["recipe_id"]
    if not isinstance(recipe_id, str) or recipe_id not in RECIPE_IDS:
        raise ValueError("Declaration requires a supported proxy recipe")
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
    declaration = ProxyDeclaration(
        Asset(asset), Source(source), first, last, _decimal_text(payload["gap_tolerance"]), recipe_id=recipe_id
    )
    retrieved_at_ms = None
    if "input_format" in payload:
        if payload["input_format"] != _SNAPSHOT or declaration.source is not Source.HYPERLIQUID:
            raise ValueError("Raw candle input requires the documented snapshot format and Hyperliquid proxy source")
        retrieved_at_ms = payload["retrieved_at_ms"]
        if type(retrieved_at_ms) is not int or retrieved_at_ms <= 0:
            raise ValueError("Snapshot retrieval time must be a positive UTC millisecond integer")
    return _Study(declaration, digest, reference, retrieved_at_ms)


def _decimal_text(value: object) -> Decimal:
    if not isinstance(value, str) or re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", value) is None:
        raise ValueError("Expected fixed-point decimal text")
    try:
        return Decimal(value)
    except InvalidOperation as error:
        raise ValueError("Invalid decimal text") from error


def _closes(path: Path, study: _Study) -> list[MinuteClose]:
    name = "minute-close CSV" if study.retrieved_at_ms is None else "raw candle snapshot"
    try:
        raw = path.read_bytes()
    except OSError as error:
        raise ValueError(f"Cannot read {name} ({error.strerror})") from error
    if sha256(raw).hexdigest() != study.input_sha256:
        raise ValueError("Input SHA-256 does not match the declaration")
    if study.retrieved_at_ms is not None:
        return _snapshot_closes(raw, study.declaration.asset, study.retrieved_at_ms)
    return _csv_closes(raw)


def _csv_closes(raw: bytes) -> list[MinuteClose]:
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


def _snapshot_closes(raw: bytes, asset: Asset, retrieved_at_ms: int) -> list[MinuteClose]:
    rows = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_fields)
    if not isinstance(rows, list) or not rows:
        raise ValueError("Raw candle response must be a nonempty JSON array")
    closes: list[MinuteClose] = []
    for index, row in enumerate(rows):
        try:
            if not isinstance(row, dict) or row.keys() != _CANDLE_FIELDS:
                raise ValueError("Expected exactly the documented candle fields")
            if row["s"] != asset.value or row["i"] != "1m":
                raise ValueError("Candle asset and interval must match the declared asset and 1m")
            start, last = row["t"], row["T"]
            if type(start) is not int or start < 0 or start % MINUTE_MS:
                raise ValueError("Candle opening window must start on a UTC minute boundary")
            end = start + MINUTE_MS
            if type(last) is not int or last != end - 1:
                raise ValueError("Candle window must end at the inclusive last millisecond")
            if end > retrieved_at_ms:
                raise ValueError("Candle completes after archive retrieval")
            if closes and start != closes[-1].as_of_ms:
                raise ValueError("Candle windows must be contiguous and in chronological order")
            opening, high, low, close, volume = (_decimal_text(row[key]) for key in ("o", "h", "l", "c", "v"))
            if not (0 < low <= min(opening, close) <= max(opening, close) <= high):
                raise ValueError("Invalid candle OHLC")
            count = row["n"]
            if type(count) is not int or count < 0 or (count > 0) != (volume > 0):
                raise ValueError("Invalid candle count or volume")
            closes.append(MinuteClose(end, close))
        except ValueError as error:
            raise ValueError(f"Raw candle snapshot row {index + 1}: {error}") from error
    return closes


def main(arguments: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Replay a predeclared same-close diagnostic from a local minute-close file.", allow_abbrev=False
    )
    parser.add_argument("declaration", type=Path, help="frozen study declaration JSON")
    parser.add_argument("closes", type=Path, help="local completed minute-close CSV or archived candle response")
    parser.add_argument("run", type=Path, help="new run directory under an existing parent")
    args = parser.parse_args(arguments)

    try:
        study = _study(args.declaration)
        payload = asdict(study.declaration)
        payload.update(input_sha256=study.input_sha256, source_reference=study.source_reference)
        if study.retrieved_at_ms is not None:
            payload.update(input_format=_SNAPSHOT, retrieved_at_ms=study.retrieved_at_ms)
        report = _archive(
            args.run,
            payload,
            lambda: replay_proxy(study.declaration, _closes(args.closes, study)),
        )
    except (OSError, ValueError) as error:
        print(f"Proxy replay: {error}", file=sys.stderr)
        return 1
    print(f"Archived {len(report.rows)} exploratory diagnostic rows in {args.run}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
