"""Zero-drift continuous arithmetic TWAP benchmark for offline research."""

from dataclasses import dataclass
from decimal import Decimal

from quant.polymarket import (
    Market,
    ProbabilityBounds,
    _decimal,
    _fresh,
    _integer,
    _normal_bounds,
    _validate_scenario_inputs,
)


@dataclass(frozen=True)
class VerifiedPrice:
    """Caller attestation for a rule-bound average, or a point when start equals through.

    The caller must independently verify the settlement source and complete coverage.
    The benchmark performs no source authentication or reconstruction.
    """

    condition_id: str
    rule_hash: str
    oracle: str
    start_ms: int
    through_ms: int
    received_ms: int
    value: Decimal
    verified: bool


def _check_price(observation: VerifiedPrice, market: Market, start_ms: int, through_ms: int, now_ms: int) -> None:
    if observation.verified is not True:
        raise ValueError("Settlement evidence must be explicitly verified")
    if (observation.condition_id, observation.rule_hash, observation.oracle) != (
        market.condition_id,
        market.rule_hash,
        market.oracle,
    ):
        raise ValueError("Settlement evidence must match the condition, rule hash and oracle")
    _integer(observation.start_ms, "start_ms")
    _integer(observation.through_ms, "through_ms")
    _integer(observation.received_ms, "received_ms")
    if (observation.start_ms, observation.through_ms) != (start_ms, through_ms):
        raise ValueError("Settlement evidence must cover the exact required interval")
    if not through_ms <= observation.received_ms <= now_ms:
        raise ValueError("Settlement evidence must have been received by the decision time")
    _decimal(observation.value, "settlement evidence", positive=True)


def twap_scenario_up(
    market: Market,
    *,
    opening: VerifiedPrice,
    closing: VerifiedPrice | None,
    futures_price: Decimal,
    oracle_price: Decimal,
    futures_source_ms: int,
    oracle_source_ms: int,
    now_ms: int,
    volatility_per_sqrt_second: Decimal,
    basis_uncertainty: Decimal,
    twap_uncertainty: Decimal,
    probability_uncertainty: Decimal,
) -> ProbabilityBounds:
    """Paper probability bounds with continuous averaging and explicit proxy allowances.

    Before market start, opening is the verified prefix of the opening lookback.
    In that case the eventual Market.strike is deliberately never read.
    During the closing lookback, closing must cover exactly through the decision.
    """
    _validate_scenario_inputs(
        futures_price=futures_price,
        oracle_price=oracle_price,
        futures_source_ms=futures_source_ms,
        oracle_source_ms=oracle_source_ms,
        now_ms=now_ms,
        volatility_per_sqrt_second=volatility_per_sqrt_second,
        basis_uncertainty=basis_uncertainty,
        twap_uncertainty=twap_uncertainty,
        probability_uncertainty=probability_uncertainty,
    )
    window_ms = market.twap_seconds * 1000
    open_start = market.start_ms - window_ms
    close_start = market.end_ms - window_ms
    if now_ms < open_start or now_ms >= market.end_ms or (now_ms == open_start and window_ms):
        raise ValueError("Decision must follow the opening window start and precede expiry")
    if window_ms and twap_uncertainty <= 0:
        raise ValueError("TWAP scenarios require an explicit positive averaging uncertainty allowance")

    _check_price(opening, market, open_start, min(now_ms, market.start_ms), now_ms)
    if now_ms >= market.start_ms and opening.value != market.strike:
        raise ValueError("Verified opening price must match the market strike")

    divisor = 1
    if now_ms < market.start_ms:
        remaining_ms = market.start_ms - now_ms
        divisor = window_ms
        displacement = (window_ms - remaining_ms) * (oracle_price - opening.value)
        fraction_remaining = remaining_ms / window_ms
        variance_ms = (close_start - market.start_ms) + window_ms / 3
        variance_ms += remaining_ms * (1 - fraction_remaining + fraction_remaining**2 / 3)
    elif now_ms > close_start:
        if closing is None:
            raise ValueError("The closing window requires verified partial-TWAP state")
        _check_price(closing, market, close_start, now_ms, now_ms)
        remaining_ms = market.end_ms - now_ms
        divisor = window_ms
        displacement = (now_ms - close_start) * (closing.value - opening.value) + remaining_ms * (
            oracle_price - opening.value
        )
        variance_ms = remaining_ms * (remaining_ms / window_ms) ** 2 / 3
    else:
        displacement = futures_price - opening.value
        variance_ms = (close_start - now_ms) + window_ms / 3

    if closing is not None and now_ms <= close_start:
        raise ValueError("Closing evidence requires an observed closing-window prefix")
    # Require the point observation at the conditioning timestamp for window prefixes.
    if now_ms < market.start_ms or now_ms > close_start:
        _fresh(oracle_source_ms, now_ms, 0)
    return _normal_bounds(
        market,
        now_ms,
        displacement=displacement,
        displacement_divisor=divisor,
        effective_seconds=variance_ms / 1000,
        volatility=volatility_per_sqrt_second,
        allowance=basis_uncertainty + twap_uncertainty,
        haircut=probability_uncertainty,
        label="uncalibrated_twap_scenario",
    )
