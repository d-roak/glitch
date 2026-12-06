"""Dated public Hyperliquid perpetual dex registry snapshots."""

from __future__ import annotations

import json
import re
from collections.abc import Iterator, Mapping
from dataclasses import dataclass
from datetime import UTC, date, datetime
from decimal import Decimal
from pathlib import Path
from tempfile import TemporaryDirectory
from types import MappingProxyType
from typing import Final, Literal, cast

from quant.data import ENDPOINTS, MAX_BYTES, _decimal, _decode, _list, _object, _post
from quant.public_http import public_request_budget

UNKNOWN_CLAMP: Final = "unknown"
_REQUIRED = {"name", "fullName", "deployer"}
_OPTIONAL = {
    "oracleUpdater",
    "feeRecipient",
    "subDeployers",
    "assetToFundingClamp",
    "assetToStreamingOiCap",
    "assetToFundingMultiplier",
    "assetToFundingInterestRate",
    "deployerFeeScale",
    "lastDeployerFeeScaleChangeTime",
}
_ADDRESS = re.compile(r"0x[0-9a-fA-F]{40}")


@dataclass(frozen=True)
class PerpDex:
    name: str
    full_name: str
    deployer: str | None
    oracle_updater: str | None
    fee_recipient: str | None
    sub_deployers: Mapping[str, frozenset[str]]
    asset_to_funding_clamp: Mapping[str, Decimal]
    asset_to_streaming_oi_cap: Mapping[str, Decimal]
    asset_to_funding_multiplier: Mapping[str, Decimal]
    asset_to_funding_interest_rate: Mapping[str, Decimal]
    deployer_fee_scale: Decimal | None
    last_deployer_fee_scale_change_time: datetime | None

    @property
    def is_native(self) -> bool:
        return self.deployer is None

    @property
    def oracle_writers(self) -> frozenset[str]:
        delegates = self.sub_deployers.get("setOracle", frozenset())
        return delegates if self.oracle_updater is None else delegates | {self.oracle_updater}

    @property
    def missing_oracle_writers(self) -> bool:
        return not self.is_native and not self.oracle_writers

    def clamp(self, asset: str) -> Decimal | Literal["unknown"]:
        """Look up the exact endpoint asset key without assuming a protocol default."""
        return self.asset_to_funding_clamp.get(asset, UNKNOWN_CLAMP)


@dataclass(frozen=True)
class PerpDexSnapshot:
    network: str
    source_date: date
    dexs: tuple[PerpDex, ...]


def _text(value: object, field: str) -> str:
    if not isinstance(value, str) or not value.strip() or value != value.strip():
        raise ValueError(f"{field} must be a nonempty string without surrounding whitespace")
    return value


def _address(value: object, field: str) -> str:
    if not isinstance(value, str) or _ADDRESS.fullmatch(value) is None:
        raise ValueError(f"{field} must be an address")
    return value.lower()


def _entries(value: object, field: str) -> Iterator[tuple[str, object]]:
    keys: set[str] = set()
    for entry in _list(value):
        pair = _list(entry)
        if len(pair) != 2:
            raise ValueError(f"{field} entries must be key/value pairs")
        key = _text(pair[0], field)
        if key in keys:
            raise ValueError(f"Duplicate {field} key: {key}")
        keys.add(key)
        yield key, pair[1]


def _numbers(value: object, field: str, dex: str) -> Mapping[str, Decimal]:
    result = {}
    for asset, raw in _entries(value, field):
        prefix, _, symbol = asset.partition(":")
        if prefix != dex or not symbol or ":" in symbol:
            raise ValueError(f"{field} asset {asset} must belong to dex {dex}")
        number = _decimal(raw, field)
        if field in {"assetToFundingClamp", "assetToStreamingOiCap"} and number < 0:
            raise ValueError(f"{field} must be nonnegative")
        result[asset] = number
    return MappingProxyType(result)


def _parse_dex(value: object) -> PerpDex:
    if not isinstance(value, dict) or not _REQUIRED <= value.keys() or value.keys() - (_REQUIRED | _OPTIONAL):
        raise ValueError("Invalid perpDexs entry fields")
    row = cast(dict[str, object], value)
    name = _text(row["name"], "name")
    if ":" in name or any(character.isspace() for character in name):
        raise ValueError("Invalid dex name")
    updater = row.get("oracleUpdater")
    recipient = row.get("feeRecipient")
    scale = row.get("deployerFeeScale")
    changed = row.get("lastDeployerFeeScaleChangeTime")
    delegates = {
        permission: frozenset(_address(address, "subDeployers") for address in _list(addresses))
        for permission, addresses in _entries(row.get("subDeployers", []), "subDeployers")
    }
    return PerpDex(
        name=name,
        full_name=_text(row["fullName"], "fullName"),
        deployer=_address(row["deployer"], "deployer"),
        oracle_updater=None if updater is None else _address(updater, "oracleUpdater"),
        fee_recipient=None if recipient is None else _address(recipient, "feeRecipient"),
        sub_deployers=MappingProxyType(delegates),
        asset_to_funding_clamp=_numbers(row.get("assetToFundingClamp", []), "assetToFundingClamp", name),
        asset_to_streaming_oi_cap=_numbers(row.get("assetToStreamingOiCap", []), "assetToStreamingOiCap", name),
        asset_to_funding_multiplier=_numbers(row.get("assetToFundingMultiplier", []), "assetToFundingMultiplier", name),
        asset_to_funding_interest_rate=_numbers(
            row.get("assetToFundingInterestRate", []), "assetToFundingInterestRate", name
        ),
        deployer_fee_scale=None if scale is None else _decimal(scale, "deployerFeeScale"),
        last_deployer_fee_scale_change_time=None
        if changed is None
        else datetime.fromisoformat(_text(changed, "lastDeployerFeeScaleChangeTime")),
    )


def parse_perp_dexs(value: object) -> tuple[PerpDex, ...]:
    """Preserve array positions as dex indices. Only index zero is native."""
    rows = _list(value)
    if not rows or rows[0] is not None:
        raise ValueError("perpDexs must start with the native null entry")
    builders = tuple(_parse_dex(row) for row in rows[1:])
    if len({dex.name for dex in builders}) != len(builders):
        raise ValueError("Duplicate perpDexs name")
    empty: Mapping[str, Decimal] = MappingProxyType({})
    native = PerpDex("", "Hyperliquid", None, None, None, MappingProxyType({}), empty, empty, empty, empty, None, None)
    return (native, *builders)


def collect_perp_dexs(*, network: str, output: Path) -> PerpDexSnapshot:
    """Collect and save one validated snapshot without replacing prior evidence."""
    if output.exists():
        raise FileExistsError(output)
    with public_request_budget(max_requests=1):
        raw = _post(network, {"type": "perpDexs"})
    source_date = datetime.now(UTC).date()
    snapshot = PerpDexSnapshot(network, source_date, parse_perp_dexs(raw))
    value = {
        "schema_version": 1,
        "source": ENDPOINTS[network],
        "network": network,
        "source_date": source_date.isoformat(),
        "perpDexs": raw,
    }
    encoded = json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode() + b"\n"
    if len(encoded) > MAX_BYTES:
        raise ValueError("perpDexs snapshot exceeds the JSON size limit")
    with TemporaryDirectory(dir=output.parent) as directory:
        staged = Path(directory) / "snapshot.json"
        staged.write_bytes(encoded)
        output.hardlink_to(staged)
    return snapshot


def load_perp_dexs(path: Path) -> PerpDexSnapshot:
    """Validate a saved registry offline before exposing its metadata."""
    with path.open("rb") as handle:
        row = _object(_decode(handle.read(MAX_BYTES + 1)), "schema_version source network source_date perpDexs")
    if type(row["schema_version"]) is not int or row["schema_version"] != 1:
        raise ValueError("perpDexs schema_version must be 1")
    network = _text(row["network"], "network")
    if network not in ENDPOINTS or row["source"] != ENDPOINTS[network]:
        raise ValueError("Invalid perpDexs source")
    date_text = _text(row["source_date"], "source_date")
    source_date = date.fromisoformat(date_text)
    if date_text != source_date.isoformat():
        raise ValueError("source_date must be YYYY-MM-DD")
    return PerpDexSnapshot(network, source_date, parse_perp_dexs(row["perpDexs"]))
