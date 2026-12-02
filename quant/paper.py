"""Offline next-open paper simulation with fixed quantities and Decimal accounting.

Funding uses the containing candle's open as an approximate settlement mark.
Settlements exactly at an open precede new orders; later settlements follow them.
Intrabar extremes reject insolvency, but exchange maintenance margin, queueing,
partial fills and liquidation penalties are not modelled. No credentials or orders.
"""

from __future__ import annotations

import time
from collections.abc import Sequence
from dataclasses import dataclass
from decimal import ROUND_DOWN, Decimal
from typing import Literal

from quant.data import INTERVAL_MS, Candle, Dataset, Funding, validate_dataset

ZERO = Decimal(0)
ONE = Decimal(1)
BPS = Decimal(10000)


@dataclass(frozen=True)
class Bracket:
    take_profit: Decimal
    stop_loss: Decimal

    def __post_init__(self) -> None:
        if any(not value.is_finite() or not ZERO < value < ONE for value in (self.take_profit, self.stop_loss)):
            raise ValueError("Bracket distances must be finite fractions in (0, 1)")


@dataclass(frozen=True)
class PaperTrade:
    timestamp_ms: int
    side: Literal["buy", "sell"]
    quantity: Decimal
    price: Decimal
    fee: Decimal
    reduce_only: bool


@dataclass(frozen=True)
class PaperResult:
    equity: tuple[Decimal, ...]
    trades: tuple[PaperTrade, ...]
    total_return: Decimal
    max_drawdown: Decimal
    funding_paid: Decimal
    skipped_entries: int


def simulate(
    candles: Sequence[Candle],
    funding: Sequence[Funding],
    signals: Sequence[float],
    *,
    initial_usdc: Decimal = Decimal("100"),
    exposure: Decimal = Decimal("0.25"),
    sz_decimals: int,
    fee_bps: Decimal,
    slippage_bps: Decimal,
    min_notional: Decimal = Decimal("10"),
    credit_funding: bool = True,
    bracket: Bracket | None = None,
) -> PaperResult:
    """Trade signal[i] at open[i+1], liquidating at the last covered candle open.

    Exposure caps entry notional as a fraction of equity, reserving entry fees.
    Price drift can subsequently increase gross exposure; fixed quantity means no
    continuous leverage targeting. A skipped entry is retried only on a new signal
    direction. Equity contains initial capital then each candle close, with final
    liquidation included in its last value. No entry occurs at the terminal open.
    Positive funding_paid is a net debit.
    Set credit_funding=False for a sensitivity run that retains payments but
    discards receipts. Candle opens approximate unavailable oracle history.
    Brackets use slipped entry prices and exit with ordinary fees/slippage.
    Reversals precede bracket checks. Opening gaps fill stops at the open and
    targets at the target. Inside a bar, funding precedes bracket fills and a
    stop wins an ambiguous double touch. A bracket exit stays flat until the
    next signal change. Intrabar exits are recorded at end_ms - 1 for accounting.
    """
    if len(candles) < 2 or len(signals) != len(candles):
        raise ValueError("expected at least 2 candles and one signal per candle")
    if type(credit_funding) is not bool:
        raise ValueError("credit_funding must be a boolean")
    if any(signal not in (-1, 0, 1) for signal in signals):
        raise ValueError("expected signals in {-1, 0, 1}")
    for name, value in (("initial_usdc", initial_usdc), ("exposure", exposure), ("min_notional", min_notional)):
        if not value.is_finite() or value <= 0:
            raise ValueError(f"expected finite positive {name}")
    if exposure > ONE:
        raise ValueError("expected exposure <= 1")
    if type(sz_decimals) is not int or not 0 <= sz_decimals <= 6:
        raise ValueError("expected integer sz_decimals in [0, 6]")
    for name, cost in (("fee_bps", fee_bps), ("slippage_bps", slippage_bps)):
        if not cost.is_finite() or not ZERO <= cost < BPS:
            raise ValueError(f"expected finite {name} in [0, 10000)")
    if fee_bps + slippage_bps >= BPS:
        raise ValueError("expected combined fees and slippage below 10000 bps")
    duration = candles[0].end_ms - candles[0].start_ms
    intervals = [name for name, milliseconds in INTERVAL_MS.items() if milliseconds == duration]
    if not intervals:
        raise ValueError("expected a supported candle interval")
    validate_dataset(
        Dataset(
            "mainnet",
            "BTC",
            intervals[0],
            candles[0].start_ms,
            candles[-1].end_ms,
            time.time_ns() // 1_000_000,
            tuple(candles),
            tuple(funding),
        )
    )

    balance = initial_usdc
    position = ZERO
    entry_price = ZERO
    funding_paid = ZERO
    skipped_entries = 0
    equity = [initial_usdc]
    trades: list[PaperTrade] = []
    fee_rate = fee_bps / BPS
    slip_rate = slippage_bps / BPS
    lot = ONE.scaleb(-sz_decimals)
    desired_previous = 0
    event_index = 0

    def mark_equity(mark: Decimal) -> Decimal:
        capital = balance + position * (mark - entry_price)
        if not capital.is_finite() or capital <= 0:
            raise ValueError("insolvent paper account; simulation rejected")
        return capital

    def execute(direction: int, quantity: Decimal, mark: Decimal, timestamp: int, *, reduce: bool) -> None:
        nonlocal balance, position, entry_price
        price = mark * (ONE + Decimal(direction) * slip_rate)
        fee = quantity * price * fee_rate
        if reduce:
            balance += position * (price - entry_price)
            position = ZERO
            entry_price = ZERO
        else:
            position = Decimal(direction) * quantity
            entry_price = price
        balance -= fee
        trades.append(PaperTrade(timestamp, "buy" if direction > 0 else "sell", quantity, price, fee, reduce))
        mark_equity(mark)

    def settle(event: Funding, mark: Decimal) -> None:
        nonlocal balance, funding_paid
        payment = position * mark * event.rate
        if not credit_funding:
            payment = max(ZERO, payment)
        funding_paid += payment
        balance -= payment
        mark_equity(mark)

    def check_bracket(candle: Candle, *, at_open: bool) -> None:
        if bracket is None or not position:
            return
        direction = 1 if position > 0 else -1
        stop = entry_price * (ONE - direction * bracket.stop_loss)
        target = entry_price * (ONE + direction * bracket.take_profit)
        adverse, favorable = candle.open, candle.open
        if not at_open:
            adverse, favorable = (candle.low, candle.high) if direction > 0 else (candle.high, candle.low)
        timestamp = candle.start_ms if at_open else candle.end_ms - 1
        if direction * (adverse - stop) <= 0:
            execute(-direction, abs(position), adverse if at_open else stop, timestamp, reduce=True)
        elif direction * (favorable - target) >= 0:
            execute(-direction, abs(position), target, timestamp, reduce=True)

    for i, candle in enumerate(candles):
        mark_equity(candle.open)
        # Boundary settlements belong to the position held before the opening order.
        if event_index < len(funding) and funding[event_index].time_ms == candle.start_ms:
            settle(funding[event_index], candle.open)
            event_index += 1
        # The dataset excludes funding at end_ms. Exit at its final covered open
        # after boundary funding, never holding into an uncovered settlement.
        desired = int(signals[i - 1]) if 0 < i < len(candles) - 1 else 0
        if desired != desired_previous:
            if position:
                execute(-1 if position > 0 else 1, abs(position), candle.open, candle.start_ms, reduce=True)
            if desired:
                price = candle.open * (ONE + Decimal(desired) * slip_rate)
                quantity = (balance * exposure / (price * (ONE + fee_rate))).quantize(lot, rounding=ROUND_DOWN)
                if quantity == 0 or quantity * price < min_notional:
                    skipped_entries += 1
                else:
                    execute(desired, quantity, candle.open, candle.start_ms, reduce=False)
            desired_previous = desired
        check_bracket(candle, at_open=True)
        # Candle extremes have no timestamps; reject insolvency before any funding
        # credit as well as after settlement, rather than assume a rescuing order.
        if position:
            mark_equity(candle.low if position > 0 else candle.high)
        while event_index < len(funding) and funding[event_index].time_ms < candle.end_ms:
            settle(funding[event_index], candle.open)
            event_index += 1
        if position:
            mark_equity(candle.low if position > 0 else candle.high)
        check_bracket(candle, at_open=False)
        equity.append(mark_equity(candle.close))

    peak = initial_usdc
    drawdown = ZERO
    for capital in equity:
        peak = max(peak, capital)
        drawdown = min(drawdown, capital / peak - ONE)
    return PaperResult(
        tuple(equity), tuple(trades), equity[-1] / initial_usdc - ONE, drawdown, funding_paid, skipped_entries
    )
