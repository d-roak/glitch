"""Synthetic 15m TWAP benchmark conditioned on completed 5m outcome signs."""

from dataclasses import dataclass, field
from decimal import Context, Decimal, localcontext
from itertools import product
from math import sqrt
from random import Random

from glitch.models.binary_fair_value import _decimal, _estimator_input

TECHNIQUE_ID = "fair_value.synthetic_segment_sign_diagnostic@1"
SEED = 101
PATHS = 32_768
HISTORIES = tuple(history for length in range(3) for history in product((False, True), repeat=length))


@dataclass(frozen=True)
class SegmentSignScenario:
    """Fixed 15m target and consecutive 5m segments sharing 60-second windows.

    The first segment and target share the opening strike. Each later segment
    opens at the previous segment's closing average. This is a synthetic
    payoff definition with Up on equality.
    """

    opening_point: Decimal
    shared_strike: Decimal
    volatility_per_sqrt_second: Decimal


@dataclass(frozen=True)
class SegmentSignRow:
    history: tuple[bool, ...]
    matches: int
    target_ups: int
    probability: Decimal | None


@dataclass(frozen=True)
class SegmentSignReport:
    scenario: SegmentSignScenario
    technique_id: str
    seed: int
    paths: int
    rows: tuple[SegmentSignRow, ...]
    label: str = field(init=False, default="synthetic_segment_sign_diagnostic")
    float_values: tuple[str, ...] = field(
        init=False, default=("opening displacement", "volatility", "Gaussian increments", "simulated price offsets")
    )


def segment_sign_diagnostic(scenario: SegmentSignScenario) -> SegmentSignReport:
    """Estimate every prefix on one seeded population without fitting or selecting histories."""
    _decimal(scenario.opening_point, "opening point", positive=True)
    _decimal(scenario.shared_strike, "shared strike", positive=True)
    _decimal(scenario.volatility_per_sqrt_second, "volatility", positive=True)
    with localcontext(Context(prec=64)):
        opening_displacement = _estimator_input(scenario.opening_point - scenario.shared_strike)
    volatility = _estimator_input(scenario.volatility_per_sqrt_second)

    # Work in price offsets from the shared strike. In the 60-second window,
    # the average increment is half the endpoint increment plus an independent
    # Gaussian residual, with variance 60/12 times volatility squared.
    gap_scale = volatility * sqrt(240)
    endpoint_scale = volatility * sqrt(60)
    residual_scale = volatility * sqrt(5)
    rng = Random(SEED)
    matches = dict.fromkeys(HISTORIES, 0)
    target_ups = dict.fromkeys(HISTORIES, 0)
    for _ in range(PATHS):
        point = opening_displacement
        # Measure the second sign from the first close rather than subtracting
        # two simulated prices that may share a much larger starting offset.
        distance_from_previous_average = opening_displacement
        completed_signs = []
        for _ in range(2):
            gap_increment = rng.gauss(0, gap_scale)
            endpoint_increment = rng.gauss(0, endpoint_scale)
            average_increment = endpoint_increment / 2 + rng.gauss(0, residual_scale)
            completed_signs.append(distance_from_previous_average + gap_increment + average_increment >= 0)
            point += gap_increment + endpoint_increment
            distance_from_previous_average = endpoint_increment - average_increment

        terminal_gap = rng.gauss(0, gap_scale)
        terminal_endpoint = rng.gauss(0, endpoint_scale)
        terminal_average = terminal_endpoint / 2 + rng.gauss(0, residual_scale)
        target_up = point + terminal_gap + terminal_average >= 0
        first_up, second_up = completed_signs
        for history in ((), (first_up,), (first_up, second_up)):
            matches[history] += 1
            target_ups[history] += target_up

    with localcontext(Context(prec=28)):
        rows = tuple(
            SegmentSignRow(
                history,
                matches[history],
                target_ups[history],
                Decimal(target_ups[history]) / Decimal(matches[history]) if matches[history] else None,
            )
            for history in HISTORIES
        )
    return SegmentSignReport(scenario, TECHNIQUE_ID, SEED, PATHS, rows)
