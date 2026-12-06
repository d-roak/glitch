"""Immutable public HYPE spot/perp inputs for the frozen carry mechanism study.

No synthetic funding, wallets, signing or order endpoints. Spot canonical flags
classify listings, not tradability: HYPE identity uses the documented token 150.
"""

from __future__ import annotations

import hashlib
import json
import re
import time
from dataclasses import dataclass
from pathlib import Path
from typing import cast
from urllib.error import URLError

from quant import data
from quant.data import Candle, Dataset
from quant.public_http import PublicRequestBudgetError, public_request_budget

DAYS = 200
DAY_MS = 24 * data.HOUR_MS
MAX_REQUESTS = 20
ARTIFACTS = ("declaration.json", "spot-metadata.json", "perp-metadata.json", "spot-candles.json", "perp-dataset.json")


@dataclass(frozen=True)
class CarryData:
    spot: tuple[Candle, ...]
    perp: Dataset
    sz_decimals: int
    spot_symbol: str


def _fields(value: object, required: str, optional: str = "") -> dict[str, object]:
    if not isinstance(value, dict) or not set(required.split()) <= set(value) <= set(
        (required + " " + optional).split()
    ):
        raise ValueError(f"Expected metadata fields {required}; allowed optional fields {optional}")
    return cast(dict[str, object], value)


def _precision(value: object, maximum: int) -> int:
    precision = data._integer(value, "szDecimals")
    if precision > maximum:
        raise ValueError(f"szDecimals must not exceed {maximum}")
    return precision


def parse_spot_metadata(value: object) -> tuple[str, int]:
    """Resolve native HYPE/USDC, rejecting symbol aliases and ambiguous identities."""
    meta = data._object(value, "tokens universe")
    tokens: dict[int, dict[str, object]] = {}
    token_ids: set[str] = set()
    for raw in data._list(meta["tokens"]):
        row = _fields(
            raw, "name index szDecimals weiDecimals tokenId isCanonical", "evmContract fullName deployerTradingFeeShare"
        )
        index = data._integer(row["index"], "token index")
        token_id = row["tokenId"]
        if not isinstance(token_id, str) or re.fullmatch(r"0x[0-9a-fA-F]{1,32}", token_id) is None:
            raise ValueError("Expected hexadecimal tokenId")
        if index in tokens or token_id.lower() in token_ids:
            raise ValueError("Duplicate spot token metadata")
        if not isinstance(row["name"], str) or not row["name"] or type(row["isCanonical"]) is not bool:
            raise ValueError("Expected token name and boolean isCanonical")
        precision = _precision(row["szDecimals"], 8)
        if not precision <= data._integer(row["weiDecimals"], "weiDecimals") <= 18:
            raise ValueError("Expected szDecimals <= weiDecimals <= 18")
        tokens[index] = row
        token_ids.add(token_id.lower())
    if (
        0 not in tokens
        or tokens[0]["name"] != "USDC"
        or tokens[0]["isCanonical"] is not True
        or 150 not in tokens
        or tokens[150]["name"] != "HYPE"
        or sum(row["name"] == "HYPE" for row in tokens.values()) != 1
        or sum(row["name"] == "USDC" for row in tokens.values()) != 1
    ):
        raise ValueError("Expected unique native HYPE token 150 and canonical USDC token 0")
    matches: list[str] = []
    seen: set[int] = set()
    pairs: set[tuple[int, int]] = set()
    for raw in data._list(meta["universe"]):
        row = data._object(raw, "name index tokens isCanonical")
        index = data._integer(row["index"], "pair index")
        legs = data._list(row["tokens"])
        if len(legs) != 2:
            raise ValueError("Spot pair must have exactly two token indexes")
        base, quote = (data._integer(leg, "pair token index") for leg in legs)
        if base not in tokens or quote not in tokens or base == quote:
            raise ValueError("Spot pair contains unknown or repeated token indexes")
        if index in seen or (base, quote) in pairs:
            raise ValueError("Duplicate or ambiguous spot pair metadata")
        if type(row["isCanonical"]) is not bool or row["name"] != ("PURR/USDC" if index == 0 else f"@{index}"):
            raise ValueError("Spot pair name/index or canonical flag mismatch")
        if index == 0 and (base != 1 or quote != 0 or tokens[base]["name"] != "PURR"):
            raise ValueError("Spot pair index 0 is reserved for PURR/USDC")
        seen.add(index)
        pairs.add((base, quote))
        if (base, quote) == (150, 0):
            matches.append(f"@{index}")
    if len(matches) != 1:
        raise ValueError("Expected one native HYPE/USDC spot market")
    return matches[0], _precision(tokens[150]["szDecimals"], 8)


def parse_perp_precision(value: object) -> int:
    meta = _fields(value, "universe collateralToken", "marginTables")
    if type(meta["collateralToken"]) is not int or meta["collateralToken"] != 0:
        raise ValueError("Native HYPE perp must have verified USDC collateral")
    seen: set[str] = set()
    precision: int | None = None
    for raw in data._list(meta["universe"]):
        row = _fields(raw, "name szDecimals", "maxLeverage marginTableId onlyIsolated isDelisted marginMode growthMode")
        name = row["name"]
        if not isinstance(name, str) or not name or name in seen:
            raise ValueError("Malformed or duplicate perpetual metadata")
        seen.add(name)
        if name == "HYPE":
            if type(row.get("isDelisted", False)) is not bool or row.get("isDelisted", False):
                raise ValueError("HYPE perpetual must be active")
            precision = _precision(row["szDecimals"], 6)
    if precision is None:
        raise ValueError("Missing native HYPE perpetual metadata")
    return precision


def parse_spot_candles(value: object, *, symbol: str, start_ms: int, end_ms: int) -> tuple[Candle, ...]:
    if not re.fullmatch(r"@[0-9]+", symbol):
        raise ValueError("Expected resolved spot symbol")
    if (
        any(data._integer(t, "window") % data.HOUR_MS for t in (start_ms, end_ms))
        or not 0 < end_ms - start_ms <= 5000 * data.HOUR_MS
    ):
        raise ValueError("Expected a bounded hourly spot window")
    raw = data._list(value)
    if len(raw) != (end_ms - start_ms) // data.HOUR_MS:
        raise ValueError("Incomplete spot candle coverage")
    candles: list[Candle] = []
    for value, start in zip(raw, range(start_ms, end_ms, data.HOUR_MS), strict=True):
        row = data._object(value, "t T s i o h l c v n")
        if row["s"] != symbol or row["i"] != "1h":
            raise ValueError("Spot candle symbol or interval mismatch")
        if data._integer(row["t"], "t") != start or data._integer(row["T"], "T") + 1 != start + data.HOUR_MS:
            raise ValueError("Spot candle gap, duplicate or disorder")
        opening, high, low, close = (data._decimal(row[key], key) for key in ("o", "h", "l", "c"))
        volume, trades = data._decimal(row["v"], "v"), data._integer(row["n"], "n")
        if min(opening, high, low, close) <= 0 or low > min(opening, close) or high < max(opening, close):
            raise ValueError("Expected positive consistent spot OHLC")
        if volume <= 0 or trades <= 0:
            raise ValueError("Spot candle liquidity must be observed; no inactive bars")
        candles.append(Candle(start, start + data.HOUR_MS, opening, high, low, close, volume, trades))
    return tuple(candles)


def _bytes(path: Path) -> bytes:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Carry artifacts must be regular files, not symlinks")
    with path.open("rb") as handle:
        raw = handle.read(data.MAX_BYTES + 1)
    if len(raw) > data.MAX_BYTES:
        raise ValueError("Carry artifact exceeds 16 MiB")
    return raw


def _hash(path: Path) -> str:
    return hashlib.sha256(_bytes(path)).hexdigest()


def _write(path: Path, value: object) -> None:
    encoded = (json.dumps(value, indent=2, sort_keys=True, allow_nan=False) + "\n").encode()
    if len(encoded) > data.MAX_BYTES:
        raise ValueError("Carry artifact exceeds 16 MiB")
    with path.open("xb") as handle:
        handle.write(encoded)


def _declaration(end_ms: int) -> dict[str, object]:
    if data._integer(end_ms, "end_ms") % DAY_MS or end_ms < DAYS * DAY_MS:
        raise ValueError("Expected complete UTC days with 200 days of history")
    if end_ms > time.time_ns() // 1_000_000 // DAY_MS * DAY_MS:
        raise ValueError("Carry window includes future or incomplete UTC days")
    return {
        "schema_version": 1,
        "network": "mainnet",
        "source": data.ENDPOINTS["mainnet"],
        "coin": "HYPE",
        "interval": "1h",
        "days": DAYS,
        "start_ms": end_ms - DAYS * DAY_MS,
        "end_ms": end_ms,
        "max_public_request_attempts": MAX_REQUESTS,
        "retry_429": False,
        "native_spot_token_index": 150,
        "quote_token_index": 0,
        "live_eligible": False,
        "metadata_source": "https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/spot",
        "code_sha256": {
            name: _hash(Path(__file__).with_name(name)) for name in ("carry_data.py", "data.py", "public_http.py")
        },
    }


def collect_carry(output: Path) -> dict[str, object]:
    """Create one fixed-window collection; preserve and report the first failure."""
    end_ms = time.time_ns() // 1_000_000 // DAY_MS * DAY_MS
    declaration = _declaration(end_ms)
    start_ms = end_ms - DAYS * DAY_MS
    output.mkdir(parents=True, exist_ok=False)
    _write(output / "declaration.json", declaration)
    status, reason = "saved", None
    with public_request_budget(max_requests=MAX_REQUESTS, retry_429=False) as budget:
        try:
            spot_meta = data._post("mainnet", {"type": "spotMeta"})
            _write(output / "spot-metadata.json", spot_meta)
            symbol, _ = parse_spot_metadata(spot_meta)
            perp_meta = data._post("mainnet", {"type": "meta"})
            _write(output / "perp-metadata.json", perp_meta)
            parse_perp_precision(perp_meta)
            raw = data._post(
                "mainnet",
                {
                    "type": "candleSnapshot",
                    "req": {"coin": symbol, "interval": "1h", "startTime": start_ms, "endTime": end_ms - 1},
                },
            )
            _write(output / "spot-candles.json", raw)
            parse_spot_candles(raw, symbol=symbol, start_ms=start_ms, end_ms=end_ms)
            perp = data.fetch_dataset(network="mainnet", coin="HYPE", interval="1h", start_ms=start_ms, end_ms=end_ms)
            data.save_dataset(perp, output / "perp-dataset.json")
            if any(bar.volume <= 0 or bar.trades <= 0 for bar in perp.candles):
                raise ValueError("Perpetual candle liquidity must be observed; no inactive bars")
        except (ValueError, URLError, TimeoutError, PublicRequestBudgetError) as error:
            status, reason = "untestable", str(error)
    summary: dict[str, object] = {
        "schema_version": 1,
        "status": status,
        "reason": reason,
        "request_attempts": budget.requests,
        "files": {name: _hash(output / name) for name in ARTIFACTS if (output / name).exists()},
    }
    _write(output / "collection.json", summary)
    return summary


def load_carry(output: Path) -> CarryData:
    """Validate frozen provenance and parse saved inputs without a network call."""
    if output.is_symlink() or not output.is_dir():
        raise ValueError("Carry collection must be a regular directory")
    manifest = data._object(
        data._decode(_bytes(output / "collection.json")), "schema_version status reason request_attempts files"
    )
    if type(manifest["schema_version"]) is not int or manifest["schema_version"] != 1:
        raise ValueError("Unsupported carry collection schema")
    if data._integer(manifest["request_attempts"], "request_attempts") > MAX_REQUESTS:
        raise ValueError("Carry collection exceeded request budget")
    files = _fields(manifest["files"], "declaration.json", " ".join(ARTIFACTS[1:]))
    for name, digest in files.items():
        if digest != _hash(output / name):
            raise ValueError("Carry artifact differs from frozen provenance")
    declaration = data._decode(_bytes(output / "declaration.json"))
    if not isinstance(declaration, dict) or json.dumps(declaration, sort_keys=True, allow_nan=False) != json.dumps(
        _declaration(data._integer(declaration.get("end_ms"), "end_ms")), sort_keys=True, allow_nan=False
    ):
        raise ValueError("Carry declaration or code differs from frozen provenance")
    if manifest["status"] == "untestable":
        if not isinstance(manifest["reason"], str) or not manifest["reason"]:
            raise ValueError("Untestable carry collection requires a reason")
        raise ValueError(f"Carry collection is untestable: {manifest['reason']}")
    if manifest["status"] != "saved" or manifest["reason"] is not None or set(files) != set(ARTIFACTS):
        raise ValueError("Malformed successful carry collection")
    symbol, spot_precision = parse_spot_metadata(data._decode(_bytes(output / "spot-metadata.json")))
    perp_precision = parse_perp_precision(data._decode(_bytes(output / "perp-metadata.json")))
    start, end = data._integer(declaration["start_ms"], "start_ms"), data._integer(declaration["end_ms"], "end_ms")
    spot = parse_spot_candles(
        data._decode(_bytes(output / "spot-candles.json")), symbol=symbol, start_ms=start, end_ms=end
    )
    perp = data.load_dataset(output / "perp-dataset.json")
    if (perp.network, perp.coin, perp.interval, perp.start_ms, perp.end_ms) != ("mainnet", "HYPE", "1h", start, end):
        raise ValueError("Perpetual dataset differs from frozen carry window")
    if any(bar.volume <= 0 or bar.trades <= 0 for bar in perp.candles):
        raise ValueError("Perpetual candle liquidity must be observed; no inactive bars")
    return CarryData(spot, perp, min(spot_precision, perp_precision), symbol)
