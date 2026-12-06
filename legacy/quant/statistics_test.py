from __future__ import annotations

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.data import Funding
from quant.paper import simulate
from quant.paper_test import HOUR, bars, funding
from quant.statistics import trade_statistics

D = Decimal


@pytest.mark.parametrize("jitter", [0, 10])
@pytest.mark.parametrize("credit", [False, True])
def test_roundtrips_reconcile_flips_fees_and_boundary_funding(jitter: int, credit: bool) -> None:
    candles = bars(["100", "100", "110", "90", "100"])
    events = tuple(Funding(i * HOUR + jitter, D(".001"), D(0)) for i in range(5))
    result = simulate(
        candles, events, [1, -1, -1, 0, 0], sz_decimals=3, fee_bps=D(9), slippage_bps=D(2), credit_funding=credit
    )
    stats = trade_statistics(result, candles, events, credit_funding=credit)
    assert abs(sum(stats.net_trade_pnls) - (result.equity[-1] - 100)) < D("1e-18")


def test_fees_can_turn_a_price_win_into_a_net_loss() -> None:
    candles = bars(["100", "100", "100.01"])
    result = simulate(candles, funding(3), [1, 1, 0], sz_decimals=3, fee_bps=D(9), slippage_bps=D(0))
    assert trade_statistics(result, candles, funding(3)).win_rate_pct == 0


def test_flat_has_no_fabricated_win_rate_or_profit_factor() -> None:
    candles = bars(["100", "100", "100"])
    result = simulate(candles, funding(3), [0, 0, 0], sz_decimals=3, fee_bps=D(9), slippage_bps=D(0))
    stats = trade_statistics(result, candles, funding(3))
    assert (stats.win_rate_pct, stats.profit_factor, stats.win_rate_lower_95_pct) == (None, None, None)


def test_rejects_unreconciled_equity() -> None:
    candles = bars(["100", "100", "100"])
    result = simulate(candles, funding(3), [0, 0, 0], sz_decimals=3, fee_bps=D(9), slippage_bps=D(0))
    with pytest.raises(ValueError, match="reconcile"):
        trade_statistics(replace(result, equity=(D(100), D(101))), candles, funding(3))


def test_no_loss_profit_factor_is_undefined_and_single_win_is_uncertain() -> None:
    candles = bars(["100", "100", "110"])
    result = simulate(candles, funding(3), [1, 1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))
    stats = trade_statistics(result, candles, funding(3))
    assert stats.profit_factor is None
    assert stats.win_rate_lower_95_pct is not None and stats.win_rate_lower_95_pct < 30
