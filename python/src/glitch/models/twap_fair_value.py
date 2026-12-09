"""Conditional same-close TWAP benchmark for offline diagnostics."""

from dataclasses import dataclass, field
from decimal import Context, Decimal, localcontext
from math import sqrt
from statistics import NormalDist
from typing import Protocol

from glitch.models.binary_fair_value import ScenarioMarket, _decimal, _estimator_input, _hash, _integer

TECHNIQUE_ID = "fair_value.conditional_twap_diagnostic@1"
WINDOW_MS = 60_000
ORACLE = "chainlink_twap60"


class TwapMarket(ScenarioMarket, Protocol):
    @property
    def asset(self) -> str: ...
    @property
    def oracle(self) -> str: ...


@dataclass(frozen=True)
class OpeningStrike:
    condition_id: str
    rule_hash: str
    source: str
    asset: str
    oracle: str
    start_ms: int
    end_ms: int
    received_ms: int
    value: Decimal


@dataclass(frozen=True)
class ClosingState:
    """Common point and, inside the closing window, an average through as_of_ms.

    Caller-verified evidence requires independent verification of the source,
    coverage, and time alignment of both observations.
    """

    source: str
    asset: str
    oracle: str
    end_ms: int
    as_of_ms: int
    received_ms: int
    point: Decimal
    prefix_average: Decimal | None
    prefix_start_ms: int | None
    prefix_through_ms: int | None


@dataclass(frozen=True)
class ConditionalTwapDiagnostic:
    condition_id: str
    rule_hash: str
    as_of_ms: int
    available_ms: int
    source: str
    probability: Decimal
    label: str = field(init=False, default="conditional_twap_diagnostic")


def twap_up_diagnostic(
    market: TwapMarket,
    opening: OpeningStrike,
    closing: ClosingState,
    *,
    volatility_per_sqrt_second: Decimal,
) -> ConditionalTwapDiagnostic:
    """Estimate Up under the same Gaussian terminal TWAP law for a shared close.

    Completed segment signs alone do not identify the conditioning state.
    Earlier observations enter the model through the current point and, once
    averaging starts, the observed closing prefix. Supply lagged volatility.
    """
    _hash(market.condition_id, "condition_id", condition=True)
    _hash(market.rule_hash, "rule_hash")
    if (
        market.asset not in ("BTC", "ETH", "SOL")
        or market.oracle != ORACLE
        or type(market.twap_seconds) is not int
        or market.twap_seconds != WINDOW_MS // 1000
    ):
        raise ValueError("Market must use the supported Chainlink TWAP definition")
    if closing.source not in ("synthetic", "caller_verified_chainlink") or opening.source != closing.source:
        raise ValueError("Opening and closing evidence must use the same supported provenance")
    if (opening.condition_id, opening.rule_hash, opening.asset, opening.oracle) != (
        market.condition_id,
        market.rule_hash,
        market.asset,
        market.oracle,
    ):
        raise ValueError("Opening evidence must match the contract identity and settlement definition")
    if (closing.asset, closing.oracle, closing.end_ms) != (market.asset, market.oracle, market.end_ms):
        raise ValueError("Closing evidence must match the common settlement definition")

    for timestamp in (
        market.start_ms,
        market.end_ms,
        opening.start_ms,
        opening.end_ms,
        opening.received_ms,
        closing.end_ms,
        closing.as_of_ms,
        closing.received_ms,
    ):
        _integer(timestamp, "evidence or market timestamp")
    if market.end_ms - market.start_ms not in (300_000, 900_000, 14_400_000):
        raise ValueError("Unsupported contract horizon")
    if not market.start_ms <= closing.as_of_ms <= closing.received_ms < market.end_ms:
        raise ValueError("Closing evidence must be observed and available while the market is open")
    if (opening.start_ms, opening.end_ms) != (market.start_ms - WINDOW_MS, market.start_ms):
        raise ValueError("Opening evidence must cover the exact opening window")
    if not opening.end_ms <= opening.received_ms <= closing.received_ms:
        raise ValueError("Opening evidence must be available by the diagnostic time")

    _decimal(market.strike, "market strike", positive=True)
    _decimal(opening.value, "opening price", positive=True)
    _decimal(closing.point, "underlying point", positive=True)
    _decimal(volatility_per_sqrt_second, "volatility", positive=True)
    if opening.value != market.strike:
        raise ValueError("Opening evidence must equal the market strike")

    window_start_ms = market.end_ms - WINDOW_MS
    remaining_ms = market.end_ms - closing.as_of_ms
    prefix_average = closing.prefix_average
    # Keep price × millisecond displacement exact before normalizing.
    with localcontext(Context(prec=64)):
        if closing.as_of_ms > window_start_ms:
            if prefix_average is None or closing.prefix_start_ms is None or closing.prefix_through_ms is None:
                raise ValueError("An in-window observation requires the closing TWAP prefix")
            _integer(closing.prefix_start_ms, "prefix_start_ms")
            _integer(closing.prefix_through_ms, "prefix_through_ms")
            if (closing.prefix_start_ms, closing.prefix_through_ms) != (window_start_ms, closing.as_of_ms):
                raise ValueError("Closing TWAP prefix must cover the exact observed interval")
            _decimal(prefix_average, "closing prefix average", positive=True)
            observed_ms = WINDOW_MS - remaining_ms
            displacement = observed_ms * (prefix_average - market.strike)
            displacement += remaining_ms * (closing.point - market.strike)
            effective_seconds = remaining_ms / 1000 * (remaining_ms / WINDOW_MS) ** 2 / 3
        else:
            if any(value is not None for value in (prefix_average, closing.prefix_start_ms, closing.prefix_through_ms)):
                raise ValueError("Closing prefix requires a positive observed interval")
            displacement = WINDOW_MS * (closing.point - market.strike)
            effective_seconds = (window_start_ms - closing.as_of_ms) / 1000 + WINDOW_MS / 3000

    probability = _twap_probability(displacement, effective_seconds, volatility_per_sqrt_second)
    return ConditionalTwapDiagnostic(
        market.condition_id, market.rule_hash, closing.as_of_ms, closing.received_ms, closing.source, probability
    )


def _twap_probability(displacement: Decimal, effective_seconds: float, volatility: Decimal) -> Decimal:
    """Apply the shared Gaussian TWAP model to a price × millisecond displacement."""
    scale = WINDOW_MS * _estimator_input(volatility) * sqrt(effective_seconds)
    return Decimal(str(NormalDist().cdf(_estimator_input(displacement) / scale)))
