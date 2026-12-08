from dataclasses import dataclass, replace
from decimal import Decimal
from math import sqrt
from random import Random

import pytest
from glitch.models.twap_fair_value import ClosingState, OpeningStrike, twap_up_diagnostic

D = Decimal
CLOSE = 20_000_000


@dataclass(frozen=True)
class Market:
    start_ms: int
    strike: Decimal
    condition_id: str
    rule_hash: str
    end_ms: int = CLOSE
    asset: str = "BTC"
    oracle: str = "chainlink_twap60"
    twap_seconds: int = 60


def opening(market: Market) -> OpeningStrike:
    return OpeningStrike(
        market.condition_id,
        market.rule_hash,
        "synthetic",
        market.asset,
        market.oracle,
        market.start_ms - 60_000,
        market.start_ms,
        market.start_ms,
        market.strike,
    )


def market_for(minutes: int, strike: str, identity: str) -> Market:
    return Market(CLOSE - minutes * 60_000, D(strike), "0x" + identity * 64, identity * 64)


def test_rejects_mismatched_opening_and_closing_evidence() -> None:
    market = market_for(15, "100", "1")
    strike = opening(market)
    now = CLOSE - 20_000
    state = ClosingState("synthetic", "BTC", market.oracle, CLOSE, now, now, D(101), D(99), CLOSE - 60_000, now)
    for evidence in (
        replace(strike, value=D(101)),
        replace(strike, source="caller_verified_chainlink"),
        replace(strike, start_ms=strike.start_ms - 1),
        replace(strike, received_ms=now + 1),
        replace(strike, condition_id="0x" + "2" * 64),
        replace(strike, rule_hash="2" * 64),
    ):
        with pytest.raises(ValueError):
            twap_up_diagnostic(market, evidence, state, volatility_per_sqrt_second=D(1))
    for evidence_state in (
        replace(state, end_ms=CLOSE + 1),
        replace(state, asset="ETH"),
        replace(state, oracle="binance_candle"),
        replace(state, prefix_average=None),
        replace(state, prefix_start_ms=CLOSE - 30_000),
        replace(state, prefix_through_ms=now - 1),
        replace(state, as_of_ms=now + 1),
        replace(state, source="unverified"),
    ):
        with pytest.raises(ValueError):
            twap_up_diagnostic(market, strike, evidence_state, volatility_per_sqrt_second=D(1))
    with pytest.raises(ValueError, match="round-trip"):
        twap_up_diagnostic(market, strike, state, volatility_per_sqrt_second=D("1.00000000000000000001"))


@pytest.mark.parametrize(("seconds_left", "prefix"), [(300, None), (60, None), (20, D("99"))])
def test_shared_close_probabilities_match_seeded_brownian_paths(seconds_left: int, prefix: Decimal | None) -> None:
    now = CLOSE - seconds_left * 1000
    state = ClosingState(
        "synthetic",
        "BTC",
        "chainlink_twap60",
        CLOSE,
        now,
        now,
        D(101),
        prefix,
        CLOSE - 60_000 if prefix is not None else None,
        now if prefix is not None else None,
    )
    markets = [market_for(5, "97", "1"), market_for(15, "100", "2"), market_for(240, "105", "3")]
    estimates = [
        twap_up_diagnostic(market, opening(market), state, volatility_per_sqrt_second=D(1)) for market in markets
    ]
    rng = Random(101)
    hits = [0, 0, 0]
    paths = 12_000
    for _ in range(paths):
        # Use the exact independent increment up to the averaging window.
        gap = max(seconds_left - 60, 0)
        price = 101 + (rng.gauss(0, sqrt(gap)) if gap else 0)
        total = float(prefix or 0) * max(60 - seconds_left, 0)
        for _ in range(min(seconds_left, 60)):
            next_price = price + rng.gauss(0, 1)
            total += (price + next_price) / 2
            price = next_price
        for index, market in enumerate(markets):
            hits[index] += total / 60 >= float(market.strike)
    for result, market, count in zip(estimates, markets, hits, strict=True):
        assert result.condition_id == market.condition_id
        assert result.rule_hash == market.rule_hash
        assert result.as_of_ms == now
        assert result.available_ms == now
        assert result.source == "synthetic"
        assert result.label == "conditional_twap_diagnostic"
        assert abs(result.probability - D(count) / D(paths)) < D("0.015")
    assert estimates[0].probability >= estimates[1].probability >= estimates[2].probability
