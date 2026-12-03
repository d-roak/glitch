"""Dated Polymarket research regimes. Resolution is offline and fails closed."""

from collections.abc import Iterable
from dataclasses import dataclass
from datetime import UTC, datetime
from decimal import Decimal
from urllib.parse import urlsplit

from quant.polymarket import Market

CHANGELOG = "https://docs.polymarket.com/changelog/predictions"
FEE_DOC = "https://docs.polymarket.com/trading/fees"
RETRIEVED_ON = "2026-12-03"
ASSETS = ("BTC", "ETH", "SOL")
INTERVALS = (300, 900, 3600, 14400)

_REFORM_MS = int(datetime(2026, 11, 20, 23, 59, tzinfo=UTC).timestamp()) * 1000
_PROTOCOL_V2_MS = int(datetime(2026, 12, 1, 19, tzinfo=UTC).timestamp()) * 1000
# Do not extrapolate the source snapshot beyond its retrieval date.
_EVIDENCE_END_MS = int(datetime(2026, 12, 4, tzinfo=UTC).timestamp()) * 1000
_PROTOCOLS = ("ctf_v1", "protocol_v2")


@dataclass(frozen=True)
class RegimeTag:
    fee_rate: Decimal
    fee_exponent: int
    maker_fee_rate: Decimal
    rebate_schedule_id: str
    settlement_rule: str
    up_inclusive: bool
    taker_delay_ms: int
    exchange_generation: str
    effective_from_ms: int
    source_urls: tuple[str, ...]
    retrieved_on: str
    evidence: str


@dataclass(frozen=True)
class ContractEvidence:
    """Parameters from an archived, condition-specific source, with bounded validity."""

    condition_id: str
    fee_rate: Decimal
    fee_exponent: int
    protocol_generation: str
    effective_from_ms: int
    effective_until_ms: int
    source_url: str


@dataclass(frozen=True)
class StudyDeclaration:
    regimes: tuple[RegimeTag, ...]
    covariates: tuple[str, ...]

    def __post_init__(self) -> None:
        if not self.regimes or any(not isinstance(regime, RegimeTag) for regime in self.regimes):
            raise ValueError("A study must declare at least one regime tag")
        if self.covariates not in ((), ("regime",)):
            raise ValueError("Unknown study covariate")


def regime_for(market: Market, timestamp_ms: int, *, evidence: ContractEvidence | None = None) -> RegimeTag:
    """Resolve the documented post-reform schedule using condition-specific inputs."""
    if market.asset not in ASSETS or market.interval_seconds not in INTERVALS:
        raise ValueError("Unknown market asset or interval")
    if type(timestamp_ms) is not int or not (
        max(_REFORM_MS, market.start_ms) <= timestamp_ms < min(market.end_ms, _EVIDENCE_END_MS)
    ):
        raise ValueError("Observation timestamp is outside the documented market regime")
    if evidence is None:
        raise ValueError("Dated contract fee and generation evidence is required")
    if evidence.condition_id != market.condition_id:
        raise ValueError("Evidence must belong to the same condition")
    if (
        type(evidence.effective_from_ms) is not int
        or type(evidence.effective_until_ms) is not int
        or not evidence.effective_from_ms <= timestamp_ms < evidence.effective_until_ms
    ):
        raise ValueError("Observation timestamp is outside the contract evidence window")
    source = urlsplit(evidence.source_url)
    if source.scheme != "https" or not source.hostname:
        raise ValueError("Contract evidence requires an HTTPS source")
    if (
        not isinstance(evidence.fee_rate, Decimal)
        or not evidence.fee_rate.is_finite()
        or evidence.fee_rate not in (Decimal("0.01"), Decimal("0.05"))
        or evidence.fee_rate != market.fee_rate
        or type(evidence.fee_exponent) is not int
        or evidence.fee_exponent != market.fee_exponent
    ):
        raise ValueError("Unknown or conflicting contract fee parameters")
    if evidence.protocol_generation not in _PROTOCOLS or (
        evidence.protocol_generation == "protocol_v2" and timestamp_ms < _PROTOCOL_V2_MS
    ):
        raise ValueError("Unknown or conflicting protocol generation")
    return RegimeTag(
        fee_rate=market.fee_rate,
        fee_exponent=market.fee_exponent,
        maker_fee_rate=Decimal(0),
        rebate_schedule_id="defi_volume_tiers_2026-11-20",
        settlement_rule=market.oracle,
        up_inclusive=market.up_inclusive,
        taker_delay_ms=150,
        exchange_generation=f"clob_v2/{evidence.protocol_generation}",
        effective_from_ms=_PROTOCOL_V2_MS if evidence.protocol_generation == "protocol_v2" else _REFORM_MS,
        source_urls=(CHANGELOG, FEE_DOC),
        retrieved_on=RETRIEVED_ON,
        evidence="documented_schedule_with_contract_evidence",
    )


def assert_single_regime(observations: Iterable[RegimeTag], declaration: StudyDeclaration) -> None:
    tags = set(observations)
    if not tags or not tags.issubset(declaration.regimes):
        raise ValueError("Missing or undeclared observation regime")
    if len(tags) > 1 and "regime" not in declaration.covariates:
        raise ValueError("Mixed regimes require a declared regime covariate")
