"""Pure Polymarket accounting and frozen paper hypotheses; no signing or I/O."""

from __future__ import annotations

import math
import re
from dataclasses import dataclass
from decimal import ROUND_CEILING, Decimal, localcontext
from statistics import NormalDist

ZERO = Decimal(0)
ONE = Decimal(1)
CLIP = Decimal(5)
EDGE_LEVELS = (Decimal("0.04"), Decimal("0.06"), Decimal("0.08"))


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


def _token(value: str) -> None:
    if not isinstance(value, str) or re.fullmatch(r"[1-9][0-9]{0,77}", value) is None or int(value) >= 2**256:
        raise ValueError("token_id must be a canonical positive uint256 decimal string")


def _side(value: str) -> None:
    if value not in ("up", "down"):
        raise ValueError("side must be up or down")


def _fresh(timestamp: int, now_ms: int, maximum: int) -> None:
    _integer(timestamp, "timestamp")
    _integer(now_ms, "now_ms")
    if type(maximum) is not int or not 0 <= maximum <= 2000:
        raise ValueError("max_age_ms must be an integer in [0, 2000]")
    if not 0 <= now_ms - timestamp <= maximum:
        raise ValueError("Observed data must not be future or stale")


def _open(market: Market, now_ms: int) -> None:
    _integer(now_ms, "now_ms")
    if not market.start_ms <= now_ms < market.end_ms:
        raise ValueError("Market must have started and must not have expired")


@dataclass(frozen=True)
class Level:
    price: Decimal
    size: Decimal

    def __post_init__(self) -> None:
        _decimal(self.price, "price", positive=True)
        _decimal(self.size, "size", positive=True)
        if self.price >= ONE:
            raise ValueError("Outcome price must be strictly between 0 and 1")


@dataclass(frozen=True)
class Book:
    condition_id: str
    token_id: str
    source_ms: int
    received_ms: int
    bids: tuple[Level, ...]
    asks: tuple[Level, ...]

    def __post_init__(self) -> None:
        _hash(self.condition_id, "condition_id", condition=True)
        _token(self.token_id)
        _integer(self.source_ms, "source_ms")
        _integer(self.received_ms, "received_ms")
        if self.source_ms > self.received_ms:
            raise ValueError("Book source timestamp must not be later than receipt")
        for index, levels in enumerate((self.bids, self.asks)):
            if (
                not isinstance(levels, tuple)
                or len(levels) > 10_000
                or any(not isinstance(item, Level) for item in levels)
            ):
                raise ValueError("Book levels must be a bounded immutable tuple of Level values")
            if any(
                (left.price <= right.price if index == 0 else left.price >= right.price)
                for left, right in zip(levels, levels[1:], strict=False)
            ):
                raise ValueError("Book levels must be unique and sorted best price first")
        if self.bids and self.asks and self.bids[0].price >= self.asks[0].price:
            raise ValueError("Book must not be locked or crossed")


@dataclass(frozen=True)
class Market:
    asset: str
    condition_id: str
    up_token: str
    down_token: str
    start_ms: int
    end_ms: int
    strike: Decimal
    oracle: str
    twap_seconds: int
    rule_hash: str
    tick_size: Decimal
    min_shares: Decimal
    fee_rate: Decimal
    fee_exponent: int
    up_inclusive: bool

    def __post_init__(self) -> None:
        if self.asset not in ("BTC", "ETH", "SOL"):
            raise ValueError("asset must be BTC, ETH, or SOL")
        _hash(self.condition_id, "condition_id", condition=True)
        _hash(self.rule_hash, "rule_hash")
        _token(self.up_token)
        _token(self.down_token)
        if self.up_token == self.down_token:
            raise ValueError("Up and Down must have distinct token identities")
        _integer(self.start_ms, "start_ms")
        _integer(self.end_ms, "end_ms")
        interval_ms = self.end_ms - self.start_ms
        if interval_ms not in (300_000, 900_000, 3_600_000, 14_400_000):
            raise ValueError("Market interval must be 300, 900, 3600, or 14400 seconds")
        _integer(self.twap_seconds, "twap_seconds")
        expected = ("binance_candle", 0) if interval_ms == 3_600_000 else ("chainlink_twap60", 60)
        if (self.oracle, self.twap_seconds) != expected:
            raise ValueError("Oracle and averaging window must match the explicitly supported payoff")
        if type(self.up_inclusive) is not bool:
            raise ValueError("up_inclusive must be an explicit boolean")
        for value, name in ((self.strike, "strike"), (self.tick_size, "tick_size"), (self.min_shares, "min_shares")):
            _decimal(value, name, positive=True)
        if self.tick_size not in tuple(
            Decimal(value) for value in ("0.1", "0.01", "0.005", "0.0025", "0.001", "0.0001")
        ):
            raise ValueError("tick_size must be 0.1, 0.01, 0.005, 0.0025, 0.001, or 0.0001")
        _decimal(self.fee_rate, "fee_rate")
        if self.fee_rate > ONE or type(self.fee_exponent) is not int or not 0 <= self.fee_exponent <= 4:
            raise ValueError("fee_rate must be in [0, 1] and fee_exponent an integer in [0, 4]")

    @property
    def interval_seconds(self) -> int:
        return (self.end_ms - self.start_ms) // 1000

    def token_for(self, side: str) -> str:
        _side(side)
        return self.up_token if side == "up" else self.down_token


@dataclass(frozen=True)
class BuyEstimate:
    condition_id: str
    token_id: str
    shares: Decimal
    notional: Decimal
    fee: Decimal
    total_cost: Decimal
    limit_price: Decimal


@dataclass(frozen=True)
class ArbitragePlan:
    kind: str
    legs: tuple[BuyEstimate, BuyEstimate]
    payout_floor: Decimal
    total_cost: Decimal
    net_floor: Decimal
    live_eligible: bool = False
    atomic: bool = False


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
        if self.label not in (
            "supplied_probability_bounds",
            "uncalibrated_normal_scenario",
            "uncalibrated_twap_scenario",
        ):
            raise ValueError("Probability bounds require an explicit supported provenance label")
        if self.live_eligible is not False:
            raise ValueError("Paper probability bounds are never live eligible")


@dataclass(frozen=True)
class PaperEntry:
    condition_id: str
    rule_hash: str
    side: str
    entered_ms: int
    cost: Decimal
    shares: Decimal
    net_edge: Decimal | None = None

    def __post_init__(self) -> None:
        _hash(self.condition_id, "condition_id", condition=True)
        _hash(self.rule_hash, "rule_hash")
        _side(self.side)
        _integer(self.entered_ms, "entered_ms")
        _decimal(self.cost, "cost", positive=True)
        _decimal(self.shares, "shares", positive=True)
        if self.shares != CLIP:
            raise ValueError("Paper tranches must contain exactly five shares")
        if self.net_edge is not None:
            _decimal(self.net_edge, "net_edge", positive=True)
            if self.net_edge + self.cost / self.shares > ONE:
                raise ValueError("Paper net edge implies a probability above one")


@dataclass(frozen=True)
class PaperPortfolio:
    cash_budget: Decimal
    entries: tuple[PaperEntry, ...] = ()
    pending: bool = False

    def __post_init__(self) -> None:
        _decimal(self.cash_budget, "cash_budget", positive=True)
        if type(self.pending) is not bool:
            raise ValueError("pending must be a boolean")
        if not isinstance(self.entries, tuple) or len(self.entries) > 10_000:
            raise ValueError("Paper entries must be a bounded immutable tuple")
        grouped: dict[str, list[PaperEntry]] = {}
        previous_time: int | None = None
        for entry in self.entries:
            if not isinstance(entry, PaperEntry):
                raise ValueError("Portfolio entries must be PaperEntry values")
            if previous_time is not None and entry.entered_ms < previous_time:
                raise ValueError("Paper entries must be chronological")
            previous_time = entry.entered_ms
            group = grouped.setdefault(entry.condition_id, [])
            if len(group) >= len(EDGE_LEVELS):
                raise ValueError("A condition permits at most three additions")
            if group and (
                entry.side != group[-1].side
                or entry.rule_hash != group[-1].rule_hash
                or entry.entered_ms - group[-1].entered_ms < 60_000
            ):
                raise ValueError("Existing condition binds side, rules, and a minimum 60-second addition interval")
            if entry.net_edge is not None:
                prior_edge = group[-1].net_edge if group else None
                if entry.net_edge < EDGE_LEVELS[len(group)] or (
                    group and (prior_edge is None or entry.net_edge <= prior_edge)
                ):
                    raise ValueError("Paper net edge must clear the tranche minimum and widen from prior evidence")
            group.append(entry)
        if self.spent > self.cash_budget:
            raise ValueError("Paper portfolio exceeds its cash and worst-case loss budget")

    @property
    def spent(self) -> Decimal:
        return sum((entry.cost for entry in self.entries), Decimal(0))


def validate_book(market: Market, book: Book, *, now_ms: int, max_age_ms: int = 2000) -> None:
    """Validate identity, timing and tick alignment before using any side of a book."""
    _open(market, now_ms)
    if book.condition_id != market.condition_id or book.token_id not in (market.up_token, market.down_token):
        raise ValueError("Book token and condition must belong to the verified market")
    _fresh(book.source_ms, now_ms, max_age_ms)
    _fresh(book.received_ms, now_ms, max_age_ms)
    if any(level.price % market.tick_size != 0 for level in (*book.bids, *book.asks)):
        raise ValueError("Book prices must conform to the market tick size")


def fee_for(market: Market, shares: Decimal, price: Decimal) -> Decimal:
    """V2 BUY fees reserve extra collateral, rounded upward to 0.00001 per level.

    This is a conservative estimate, not exchange-confirmed fees. Builder fees
    are unsupported: callers must not attach a fee-charging builder route.
    """
    _decimal(shares, "shares", positive=True)
    _decimal(price, "price", positive=True)
    if price >= ONE:
        raise ValueError("Fee price must be strictly between 0 and 1")
    with localcontext() as context:
        context.prec = 60
        fee = shares * market.fee_rate * (price * (ONE - price)) ** market.fee_exponent
        return fee.quantize(Decimal("0.00001"), rounding=ROUND_CEILING)


def estimate_buy(market: Market, book: Book, shares: Decimal, *, now_ms: int, max_age_ms: int = 2000) -> BuyEstimate:
    validate_book(market, book, now_ms=now_ms, max_age_ms=max_age_ms)
    _decimal(shares, "shares", positive=True)
    if shares < market.min_shares or shares % Decimal("0.01") != 0:
        raise ValueError("Shares must meet the minimum order size and two-decimal order precision")
    remaining, notional, fee, limit = shares, ZERO, ZERO, ZERO
    with localcontext() as context:
        context.prec = 60
        for level in book.asks:
            quantity = min(remaining, level.size)
            notional += (quantity * level.price).quantize(Decimal("0.000001"), rounding=ROUND_CEILING)
            fee += fee_for(market, quantity, level.price)
            limit = level.price
            remaining -= quantity
            if remaining == 0:
                break
    if remaining > 0:
        raise ValueError("Insufficient executable ask depth for the entire requested quantity")
    return BuyEstimate(market.condition_id, book.token_id, shares, notional, fee, notional + fee, limit)


def _pair(kind: str, first: BuyEstimate, second: BuyEstimate, buffer_per_share: Decimal) -> ArbitragePlan | None:
    _decimal(buffer_per_share, "buffer_per_share")
    if buffer_per_share > ONE:
        raise ValueError("buffer_per_share must be no more than one collateral unit")
    cost = first.total_cost + second.total_cost
    floor = first.shares
    net = floor - cost
    if net <= 0 or net < first.shares * buffer_per_share:
        return None
    return ArbitragePlan(kind, (first, second), floor, cost, net)


def complete_set(
    market: Market,
    up: Book,
    down: Book,
    shares: Decimal,
    *,
    now_ms: int,
    buffer_per_share: Decimal = Decimal("0.01"),
    max_age_ms: int = 2000,
) -> ArbitragePlan | None:
    if (up.token_id, down.token_id) != (market.up_token, market.down_token):
        raise ValueError("A complete set requires the distinct Up and Down outcome tokens")
    return _pair(
        "same_condition_complete_set",
        estimate_buy(market, up, shares, now_ms=now_ms, max_age_ms=max_age_ms),
        estimate_buy(market, down, shares, now_ms=now_ms, max_age_ms=max_age_ms),
        buffer_per_share,
    )


def threshold_dominance(
    low: Market,
    low_up: Book,
    high: Market,
    high_down: Book,
    shares: Decimal,
    *,
    now_ms: int,
    buffer_per_share: Decimal = Decimal("0.01"),
    max_age_ms: int = 2000,
) -> ArbitragePlan | None:
    if (
        low.condition_id == high.condition_id
        or low.asset != high.asset
        or low.end_ms != high.end_ms
        or (low.oracle, low.twap_seconds, low.up_inclusive) != (high.oracle, high.twap_seconds, high.up_inclusive)
        or low.strike >= high.strike
        or low_up.token_id != low.up_token
        or high_down.token_id != high.down_token
        or {low.up_token, low.down_token} & {high.up_token, high.down_token}
    ):
        raise ValueError("Threshold dominance requires ordered strikes and identical verified terminal payoff rules")
    return _pair(
        "same_terminal_threshold_dominance",
        estimate_buy(low, low_up, shares, now_ms=now_ms, max_age_ms=max_age_ms),
        estimate_buy(high, high_down, shares, now_ms=now_ms, max_age_ms=max_age_ms),
        buffer_per_share,
    )


def _validate_scenario_inputs(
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
) -> None:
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


def _estimator_input(value: Decimal) -> float:
    converted = float(value)
    if not math.isfinite(converted) or Decimal(str(converted)) != value:
        raise ValueError("Estimator input must round-trip through float")
    return converted


def scenario_up(
    market: Market,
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
    horizon = _estimator_input(Decimal(market.end_ms - now_ms) / 1000)
    if horizon <= market.twap_seconds:
        raise ValueError("The final averaging window requires unavailable verified partial-TWAP state")
    if market.twap_seconds and twap_uncertainty <= 0:
        raise ValueError("TWAP scenarios require an explicit positive averaging uncertainty allowance")
    return _normal_bounds(
        market,
        now_ms,
        displacement=futures_price - market.strike,
        displacement_divisor=1,
        effective_seconds=horizon,
        volatility=volatility_per_sqrt_second,
        allowance=basis_uncertainty + twap_uncertainty,
        haircut=probability_uncertainty,
        label="uncalibrated_normal_scenario",
    )


def _normal_bounds(
    market: Market,
    now_ms: int,
    *,
    displacement: Decimal,
    displacement_divisor: int,
    effective_seconds: float,
    volatility: Decimal,
    allowance: Decimal,
    haircut: Decimal,
    label: str,
) -> ProbabilityBounds:
    scale = _estimator_input(volatility) * math.sqrt(effective_seconds) * displacement_divisor
    normal = NormalDist()
    allowance *= displacement_divisor
    lower_cdf = normal.cdf(_estimator_input(displacement - allowance) / scale)
    upper_cdf = normal.cdf(_estimator_input(displacement + allowance) / scale)
    # The shortest decimal representation preserves each float on conversion back.
    lower = max(ZERO, Decimal(str(lower_cdf)) - haircut)
    upper = min(ONE, Decimal(str(upper_cdf)) + haircut)
    return ProbabilityBounds(market.condition_id, market.rule_hash, now_ms, lower, upper, label)


def incremental_entry(
    market: Market,
    book: Book,
    bounds: ProbabilityBounds,
    portfolio: PaperPortfolio,
    *,
    side: str,
    now_ms: int,
) -> tuple[PaperPortfolio, BuyEstimate | None]:
    """Record a full-depth paper acquisition; never infer an actual order or fill.

    Spent collateral is the worst-case loss reserve and is never recycled here.
    Reconciliation, exits and live execution belong to separate boundaries.
    """
    _side(side)
    _open(market, now_ms)
    _fresh(bounds.as_of_ms, now_ms, 2000)
    if (bounds.condition_id, bounds.rule_hash) != (market.condition_id, market.rule_hash):
        raise ValueError("Probability bounds must bind to the exact verified condition and rules")
    if book.token_id != market.token_for(side):
        raise ValueError("Book must match the requested outcome side")
    previous = [entry for entry in portfolio.entries if entry.condition_id == market.condition_id]
    if previous and (previous[-1].side != side or previous[-1].rule_hash != market.rule_hash):
        raise ValueError("Incremental entries cannot switch outcome side or change verified rules")
    if portfolio.entries and now_ms < portfolio.entries[-1].entered_ms:
        raise ValueError("A paper decision cannot precede existing portfolio entries")
    if (
        portfolio.pending
        or len(previous) >= len(EDGE_LEVELS)
        or (previous and now_ms - previous[-1].entered_ms < 60_000)
        or market.end_ms - now_ms <= market.twap_seconds * 1000
    ):
        return portfolio, None
    estimate = estimate_buy(market, book, CLIP, now_ms=now_ms)
    conservative_probability = bounds.lower if side == "up" else ONE - bounds.upper
    net_edge = conservative_probability - estimate.total_cost / CLIP
    prior_edge = previous[-1].net_edge if previous else None
    if previous and (prior_edge is None or net_edge <= prior_edge):
        return portfolio, None
    if net_edge < EDGE_LEVELS[len(previous)] or portfolio.spent + estimate.total_cost > portfolio.cash_budget:
        return portfolio, None
    entry = PaperEntry(market.condition_id, market.rule_hash, side, now_ms, estimate.total_cost, CLIP, net_edge)
    return PaperPortfolio(portfolio.cash_budget, (*portfolio.entries, entry), False), estimate
