"""Round-trip statistics for the fixed-quantity paper engine, including funding."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from decimal import Decimal

from quant.data import Candle, Funding
from quant.paper import PaperResult

D = Decimal


@dataclass(frozen=True)
class Statistics:
    return_pct: Decimal
    drawdown_pct: Decimal
    trades: int
    win_rate_pct: Decimal | None
    win_rate_lower_95_pct: Decimal | None
    profit_factor: Decimal | None
    average_win_usdc: Decimal | None
    average_loss_usdc: Decimal | None
    worst_trade_usdc: Decimal | None
    max_losing_streak: int
    fees_usdc: Decimal
    funding_paid_usdc: Decimal
    net_trade_pnls: tuple[Decimal, ...]


def trade_statistics(
    result: PaperResult, candles: Sequence[Candle], funding: Sequence[Funding], *, credit_funding: bool = True
) -> Statistics:
    """Reconcile round trips to equity before reporting any win-rate statistic."""
    if not candles or len(result.trades) % 2:
        raise ValueError("Expected candles and complete entry/exit pairs")
    marks = {bar.start_ms: bar.open for bar in candles}
    duration = candles[0].end_ms - candles[0].start_ms
    pnls: list[Decimal] = []
    for entry, exit in zip(result.trades[::2], result.trades[1::2], strict=True):
        if entry.reduce_only or not exit.reduce_only or entry.side == exit.side or entry.quantity != exit.quantity:
            raise ValueError("Expected matched opposite-side entry and reduce-only exit")
        sign = D(1) if entry.side == "buy" else D(-1)
        payment = D(0)
        for event in funding:
            # Boundary funding settles before orders, including same-time flips.
            if entry.timestamp_ms < event.time_ms <= exit.timestamp_ms:
                value = sign * entry.quantity * marks[event.time_ms // duration * duration] * event.rate
                payment += value if credit_funding else max(D(0), value)
        pnls.append(sign * entry.quantity * (exit.price - entry.price) - entry.fee - exit.fee - payment)
    if abs(sum(pnls, D(0)) - (result.equity[-1] - result.equity[0])) > D("1e-18"):
        raise ValueError("Round-trip accounting does not reconcile to paper equity")
    gains = [value for value in pnls if value > 0]
    losses = [value for value in pnls if value < 0]
    wins, count = len(gains), len(pnls)
    win_rate = D(wins) / count if count else None
    lower = None
    if win_rate is not None:
        z = D("1.96")
        center = win_rate + z * z / (2 * count)
        radius = z * (win_rate * (1 - win_rate) / count + z * z / (4 * count * count)).sqrt()
        lower = max(D(0), (center - radius) / (1 + z * z / count)) * 100
    streak = worst_streak = 0
    for value in pnls:
        streak = streak + 1 if value < 0 else 0
        worst_streak = max(streak, worst_streak)
    return Statistics(
        result.total_return * 100,
        result.max_drawdown * 100,
        count,
        win_rate * 100 if win_rate is not None else None,
        lower,
        sum(gains, D(0)) / -sum(losses, D(0)) if losses else None,
        sum(gains, D(0)) / len(gains) if gains else None,
        sum(losses, D(0)) / len(losses) if losses else None,
        min(pnls) if pnls else None,
        worst_streak,
        sum((trade.fee for trade in result.trades), D(0)),
        result.funding_paid,
        tuple(pnls),
    )
