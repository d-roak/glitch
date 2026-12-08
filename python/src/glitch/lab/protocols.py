"""Typed interfaces for offline research techniques."""

from collections.abc import Mapping
from dataclasses import dataclass
from decimal import Decimal
from types import MappingProxyType
from typing import Literal, Protocol

from .pit import PitView

type Layer = Literal["signal", "filter", "sizer", "executor", "guard"]
type Side = Literal["buy", "sell"]


@dataclass(frozen=True, slots=True)
class Forecast:
    decision_ms: int
    instrument: str
    direction: int | None
    prob_up: Decimal | None
    prob_lower: Decimal | None
    meta: Mapping[str, str]

    def __post_init__(self) -> None:
        if (self.direction is None) == (self.prob_up is None):
            raise ValueError("forecast requires exactly one of direction and prob_up")
        if self.direction is not None and (type(self.direction) is not int or self.direction not in (-1, 0, 1)):
            raise ValueError("direction must be -1, 0 or 1")
        for probability in (self.prob_up, self.prob_lower):
            if probability is not None and (
                not isinstance(probability, Decimal) or not probability.is_finite() or not 0 <= probability <= 1
            ):
                raise ValueError("probabilities must be finite decimals between zero and one")
        if self.prob_lower is not None and (self.prob_up is None or self.prob_lower > self.prob_up):
            raise ValueError("lower bound requires a probability at or above the bound")
        object.__setattr__(self, "meta", MappingProxyType(dict(self.meta)))


@dataclass(frozen=True, slots=True)
class Veto:
    reason: str


@dataclass(frozen=True, slots=True)
class SizingContext:
    max_size: Decimal
    max_notional: Decimal


@dataclass(frozen=True, slots=True)
class OrderIntent:
    instrument: str
    side: Side
    size: Decimal


@dataclass(frozen=True, slots=True)
class OrderPlan:
    intent: OrderIntent
    limit_price: Decimal
    fee: Decimal


@dataclass(frozen=True, slots=True)
class AccountState:
    cash: Decimal
    gross_exposure: Decimal


class RiskViolation(ValueError):
    """A paper plan violates a declared guard."""


class CostModel(Protocol):
    def fee(self, intent: OrderIntent, price: Decimal, /) -> Decimal: ...


class SignalLayer(Protocol):
    def forecast(self, view: PitView, /) -> Forecast: ...


class FilterLayer(Protocol):
    def veto(self, view: PitView, forecast: Forecast, /) -> Veto | None: ...


class SizerLayer(Protocol):
    def size(self, forecast: Forecast, ctx: SizingContext, /) -> Decimal: ...


class ExecutorLayer(Protocol):
    def plan(self, intent: OrderIntent, view: PitView, costs: CostModel, /) -> tuple[OrderPlan, ...]: ...


class GuardLayer(Protocol):
    def check(self, state: AccountState, plan: OrderPlan, /) -> None: ...
