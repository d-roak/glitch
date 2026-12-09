"""Chronological same-close TWAP diagnostics on completed minute-close proxies."""

from collections.abc import Sequence
from dataclasses import dataclass, field
from decimal import Context, Decimal, localcontext
from hashlib import sha256
from itertools import combinations

from glitch.models.binary_fair_value import _decimal, _integer
from glitch.models.twap_fair_value import WINDOW_MS, _twap_probability
from glitch.models.volatility import MINUTE_MS, Asset, Estimator, Forecast, MinuteClose, Source, forecasts

HORIZONS = (5, 15, 240)
STEP_MS = 15 * MINUTE_MS
LEAD_MS = 5 * MINUTE_MS
VARIANTS = (Estimator.TRAILING, Estimator.EWMA)
RECIPE_ID = "fair_value.same_close_minute_proxy@1"


@dataclass(frozen=True)
class ProxyDeclaration:
    asset: Asset
    source: Source
    first_close_ms: int
    last_close_ms: int
    gap_tolerance: Decimal
    recipe_id: str = field(init=False, default=RECIPE_ID)
    variants: tuple[Estimator, ...] = field(init=False, default=VARIANTS)

    def __post_init__(self) -> None:
        if not isinstance(self.asset, Asset) or not isinstance(self.source, Source):
            raise ValueError("Declare a supported asset and either synthetic or Hyperliquid proxy evidence")
        for timestamp in (self.first_close_ms, self.last_close_ms):
            _integer(timestamp, "close timestamp")
            if timestamp % STEP_MS:
                raise ValueError("Trial closes must be on UTC 15-minute boundaries")
        if not HORIZONS[-1] * MINUTE_MS <= self.first_close_ms <= self.last_close_ms:
            raise ValueError("The chronological range must be nonempty and allow the 4h opening")
        _decimal(self.gap_tolerance, "gap tolerance")
        if self.gap_tolerance > 1:
            raise ValueError("Gap tolerance must be at most one")


@dataclass(frozen=True)
class HorizonOutcome:
    minutes: int
    strike_proxy: Decimal
    up: bool
    probability: Decimal | None
    brier: Decimal | None


@dataclass(frozen=True)
class ProxyTrial:
    close_ms: int
    as_of_ms: int
    estimator: Estimator
    terminal_proxy: Decimal
    horizons: tuple[HorizonOutcome, ...]
    maximum_ordering_gap: Decimal | None
    gap_exceeds_tolerance: bool | None
    error: str | None


@dataclass(frozen=True)
class ProxyReport:
    declaration: ProxyDeclaration
    input_sha256: str
    rows: tuple[ProxyTrial, ...]
    evidence: str = field(init=False, default="exploratory")
    label: str = field(init=False, default="same_close_minute_proxy_diagnostic")
    float_values: tuple[str, ...] = field(
        init=False,
        default=("volatility estimator returns and variance", "sigma", "effective time", "displacement", "CDF"),
    )


def replay_proxy(declaration: ProxyDeclaration, closes: Sequence[MinuteClose]) -> ProxyReport:
    """Account for each declared close and estimator without selecting results."""
    start = declaration.first_close_ms - HORIZONS[-1] * MINUTE_MS
    end = declaration.last_close_ms
    evidence = tuple(bar for bar in closes if start <= bar.as_of_ms <= end)
    if not evidence or evidence[0].as_of_ms != start or evidence[-1].as_of_ms != end:
        raise ValueError("Minute closes must cover the declared openings through the final trial close")
    predictions = {pair[0].as_of_ms: pair for pair in forecasts(evidence[:-1])}
    prices = {bar.as_of_ms: bar.price for bar in evidence}
    if evidence[-2].as_of_ms != end - MINUTE_MS:
        raise ValueError("Minute closes must be contiguous and in chronological order")

    digest = sha256()
    for bar in evidence:
        digest.update(f"{bar.as_of_ms},{bar.price}\n".encode("ascii"))

    rows = []
    with localcontext(Context(prec=28)):
        for close_ms in range(declaration.first_close_ms, end + 1, STEP_MS):
            as_of_ms = close_ms - LEAD_MS
            for prediction in predictions[as_of_ms]:
                rows.append(_score_trial(declaration, prices, close_ms, prediction))
    return ProxyReport(declaration, digest.hexdigest(), tuple(rows))


def _score_trial(
    declaration: ProxyDeclaration, prices: dict[int, Decimal], close_ms: int, prediction: Forecast
) -> ProxyTrial:
    terminal = prices[close_ms]
    point = prices[prediction.as_of_ms]
    strikes = tuple(prices[close_ms - minutes * MINUTE_MS] for minutes in HORIZONS)
    sigma = prediction.sigma
    probabilities: tuple[Decimal, ...] = ()
    error = None
    if sigma is None:
        error = "volatility unavailable"
    else:
        effective_seconds = (LEAD_MS - WINDOW_MS) / 1000 + WINDOW_MS / 3000
        try:
            with localcontext(Context(prec=64)):
                probabilities = tuple(
                    _twap_probability(WINDOW_MS * (point - strike), effective_seconds, sigma) for strike in strikes
                )
        except ValueError as exc:
            error = str(exc)

    outcomes = []
    for index, (minutes, strike) in enumerate(zip(HORIZONS, strikes, strict=True)):
        probability = probabilities[index] if probabilities else None
        up = terminal >= strike
        brier = (probability - int(up)) ** 2 if probability is not None else None
        outcomes.append(HorizonOutcome(minutes, strike, up, probability, brier))

    gap = _ordering_gap(strikes, probabilities) if probabilities else None
    return ProxyTrial(
        close_ms,
        prediction.as_of_ms,
        prediction.estimator,
        terminal,
        tuple(outcomes),
        gap,
        gap > declaration.gap_tolerance if gap is not None else None,
        error,
    )


def _ordering_gap(strikes: tuple[Decimal, ...], probabilities: tuple[Decimal, ...]) -> Decimal:
    """Largest pairwise violation, including separation at identical strikes."""
    gap = Decimal(0)
    for (low, lower_strike_probability), (high, higher_strike_probability) in combinations(
        sorted(zip(strikes, probabilities, strict=True)), 2
    ):
        difference = higher_strike_probability - lower_strike_probability
        gap = max(gap, abs(difference) if low == high else difference)
    return gap
