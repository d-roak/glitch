"""Offline fair-value techniques for binary payoff research."""

from __future__ import annotations

import math
import re
from dataclasses import dataclass
from decimal import Decimal
from statistics import NormalDist
from typing import Protocol

TECHNIQUE_ID = "fair_value.scenario_up@1"
ZERO = Decimal(0)
ONE = Decimal(1)


class ScenarioMarket(Protocol):
    """Payoff inputs from a validated market definition."""

    @property
    def condition_id(self) -> str: ...
    @property
    def rule_hash(self) -> str: ...
    @property
    def start_ms(self) -> int: ...
    @property
    def end_ms(self) -> int: ...
    @property
    def strike(self) -> Decimal: ...
    @property
    def twap_seconds(self) -> int: ...


def _decimal(value: Decimal, name: str, *, positive: bool = False) -> None:
    if not isinstance(value, Decimal) or not value.is_finite():
        raise ValueError(f"{name} must be a finite Decimal")
    if len(value.as_tuple().digits) > 24 or abs(value.adjusted()) > 18 or value > Decimal("1e12"):
        raise ValueError(f"{name} exceeds supported precision or magnitude")
    if value < 0 or (positive and value == 0):
        raise ValueError(f"{name} must be {'positive' if positive else 'nonnegative'}")


def _integer(value: int, name: str) -> None:
    if type(value) is not int or not 0 <= value <= 2**53:
        raise ValueError(f"{name} must be a nonnegative bounded integer")


def _hash(value: str, name: str, *, condition: bool = False) -> None:
    if not isinstance(value, str) or re.fullmatch(r"0x[0-9a-f]{64}" if condition else r"[0-9a-f]{64}", value) is None:
        raise ValueError(f"{name} must be a canonical hexadecimal hash")


def _fresh(timestamp: int, now_ms: int, maximum: int) -> None:
    _integer(timestamp, "timestamp")
    _integer(now_ms, "now_ms")
    if type(maximum) is not int or not 0 <= maximum <= 2000:
        raise ValueError("max_age_ms must be an integer in [0, 2000]")
    if not 0 <= now_ms - timestamp <= maximum:
        raise ValueError("Observed data must not be future or stale")


def _open(market: ScenarioMarket, now_ms: int) -> None:
    _integer(now_ms, "now_ms")
    if not market.start_ms <= now_ms < market.end_ms:
        raise ValueError("Market must have started and must not have expired")


@dataclass(frozen=True)
class ProbabilityBounds:
    condition_id: str
    rule_hash: str
    as_of_ms: int
    lower: Decimal
    upper: Decimal
    label: str
    live_eligible: bool = False

    def __post_init__(self) -> None:
        _hash(self.condition_id, "condition_id", condition=True)
        _hash(self.rule_hash, "rule_hash")
        _integer(self.as_of_ms, "as_of_ms")
        _decimal(self.lower, "lower")
        _decimal(self.upper, "upper")
        if not self.lower <= self.upper <= ONE:
            raise ValueError("Probability bounds must satisfy 0 <= lower <= upper <= 1")
        if self.label not in ("supplied_probability_bounds", "uncalibrated_normal_scenario"):
            raise ValueError("Probability bounds require an explicit supported provenance label")
        if self.live_eligible is not False:
            raise ValueError("Paper probability bounds are never live eligible")


def scenario_up(
    market: ScenarioMarket,
    *,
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
    """Uncalibrated normal-price scenario, with explicit uncertainty deductions.

    Volatility is in underlying-price units per square-root second. Basis and
    TWAP uncertainties are price-unit allowances, not measured confidence bounds.
    This cannot reproduce Chainlink's unpublished TWAP calculation or hedge a binary.
    """
    _open(market, now_ms)
    _fresh(futures_source_ms, now_ms, 2000)
    _fresh(oracle_source_ms, now_ms, 2000)
    for value, name in (
        (futures_price, "futures_price"),
        (oracle_price, "oracle_price"),
        (volatility_per_sqrt_second, "volatility_per_sqrt_second"),
    ):
        _decimal(value, name, positive=True)
    _decimal(basis_uncertainty, "basis_uncertainty")
    _decimal(twap_uncertainty, "twap_uncertainty")
    _decimal(probability_uncertainty, "probability_uncertainty", positive=True)
    if probability_uncertainty >= ONE:
        raise ValueError("probability_uncertainty must be strictly between zero and one")
    if basis_uncertainty < abs(futures_price - oracle_price):
        raise ValueError("Basis uncertainty must cover the observed futures/oracle price difference")

    def estimator_input(value: Decimal) -> float:
        converted = float(value)
        if not math.isfinite(converted) or Decimal(str(converted)) != value:
            raise ValueError("Estimator input must round-trip through float")
        return converted

    horizon = estimator_input(Decimal(market.end_ms - now_ms) / 1000)
    if horizon <= market.twap_seconds:
        raise ValueError("The final averaging window requires unavailable verified partial-TWAP state")
    if market.twap_seconds and twap_uncertainty <= 0:
        raise ValueError("TWAP scenarios require an explicit positive averaging uncertainty allowance")
    scale = estimator_input(volatility_per_sqrt_second) * math.sqrt(horizon)
    displacement = futures_price - market.strike
    allowance = basis_uncertainty + twap_uncertainty
    normal = NormalDist()
    lower_cdf = normal.cdf(estimator_input(displacement - allowance) / scale)
    upper_cdf = normal.cdf(estimator_input(displacement + allowance) / scale)
    # The shortest decimal representation preserves each float on conversion back.
    lower = max(ZERO, Decimal(str(lower_cdf)) - probability_uncertainty)
    upper = min(ONE, Decimal(str(upper_cdf)) + probability_uncertainty)
    return ProbabilityBounds(
        market.condition_id, market.rule_hash, now_ms, lower, upper, "uncalibrated_normal_scenario"
    )
