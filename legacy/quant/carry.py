"""Offline fixed-quantity spot/perpetual carry with separately checked perp cash.

Fees are USDC-equivalent accounting proxies. Equal quantities do not reconstruct
exchange fee-token deductions, net received spot inventory, or residual dust.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from decimal import ROUND_DOWN, Decimal

from quant.data import Candle, Dataset, Funding, validate_dataset

D = Decimal


@dataclass(frozen=True)
class CarryResult:
    return_pct: Decimal
    drawdown_pct: Decimal
    basis_pnl_usdc: Decimal
    spot_pnl_usdc: Decimal
    perp_pnl_usdc: Decimal
    funding_received_usdc: Decimal
    fees_usdc: Decimal
    quantity: Decimal
    entry_ms: int
    exit_ms: int
    perp_min_buffer_usdc: Decimal
    equity: tuple[Decimal, ...]
    final_equity_usdc: Decimal
    fee_accounting: str = "USDC_equivalent_proxy_not_feeToken_or_net_spot_inventory_reconstruction"


def simulate_carry(
    spot: Sequence[Candle],
    perp: Sequence[Candle],
    funding: Sequence[Funding],
    *,
    sz_decimals: int,
    stress: bool = False,
    credit_funding: bool = True,
) -> CarryResult:
    """Use candle-open funding proxies, never spot gains to restore perp margin.

    Base fees are 7/4.5 bps spot/perp and 2 bps adverse slippage per fill;
    stress uses 14/9 bps and 10 bps. Signed funding is retained unless the
    explicit diagnostic discards receipts. Drawdown samples combined equity
    after entry, at candle closes and after exit. The independent perp account
    additionally passes a conservative 10%-notional maintenance proxy at each
    open/high/close before and after funding. This is not exchange liquidation.
    """
    if type(sz_decimals) is not int or not 0 <= sz_decimals <= 6:
        raise ValueError("sz_decimals must be an integer from 0 to 6")
    if type(stress) is not bool or type(credit_funding) is not bool:
        raise ValueError("stress and credit_funding must be booleans")
    if len(spot) != len(perp) or len(spot) < 2:
        raise ValueError("Carry requires at least two matching hourly spot/perp candles")
    for candles in (spot, perp):
        # Reuse the structural validator with the actual perp event coverage.
        # This does not accrue funding to spot or fabricate spot funding events.
        validate_dataset(
            Dataset(
                "mainnet",
                "HYPE",
                "1h",
                candles[0].start_ms,
                candles[-1].end_ms,
                candles[-1].end_ms,
                tuple(candles),
                tuple(funding),
            )
        )
        if any(candle.volume == 0 or candle.trades == 0 for candle in candles):
            raise ValueError("Carry requires observed liquidity in every spot and perp candle")
    if any(a.start_ms != b.start_ms or a.end_ms != b.end_ms for a, b in zip(spot, perp, strict=True)):
        raise ValueError("Spot and perpetual candle windows must match")

    spot_rate = D(14 if stress else 7) / 10000
    perp_rate = (D(9) if stress else D("4.5")) / 10000
    slip = D(10 if stress else 2) / 10000
    spot_entry = spot[0].open * (1 + slip)
    perp_entry = perp[0].open * (1 - slip)
    quantity = (D(25) / (spot_entry * (1 + spot_rate))).quantize(D(1).scaleb(-sz_decimals), rounding=ROUND_DOWN)
    if quantity <= 0 or min(quantity * spot_entry, quantity * perp_entry) < 10:
        raise ValueError("Rounded carry entry requires at least 10 USDC notional on each leg")
    spot_entry_fee = quantity * spot_entry * spot_rate
    perp_entry_fee = quantity * perp_entry * perp_rate
    fees = spot_entry_fee + perp_entry_fee
    # This cash is the only collateral backing the short. Spot remains unavailable.
    perp_cash = D(100) - quantity * spot_entry - fees
    if quantity * perp_entry > perp_cash:
        raise ValueError("Perpetual entry notional exceeds its independent cash collateral")
    entry_ms, exit_ms = spot[0].start_ms, spot[-1].start_ms
    received = D(0)
    min_buffer = perp_cash
    equity = [D(100)]

    def check_perp(mark: Decimal) -> None:
        nonlocal min_buffer
        buffer = perp_cash + quantity * (perp_entry - mark) - quantity * mark * D("0.1")
        if not buffer.is_finite() or buffer <= 0:
            raise ValueError("Unsafe independent perpetual margin under 10% maintenance proxy")
        min_buffer = min(min_buffer, buffer)

    def combined(spot_mark: Decimal, perp_mark: Decimal) -> Decimal:
        value = perp_cash + quantity * spot_mark + quantity * (perp_entry - perp_mark)
        if not value.is_finite() or value <= 0:
            raise ValueError("Insolvent combined carry account")
        return value

    equity.append(combined(spot[0].open, perp[0].open))
    for index, (spot_bar, perp_bar, event) in enumerate(zip(spot, perp, funding, strict=True)):
        terminal = index == len(spot) - 1
        marks = (perp_bar.open,) if terminal else (perp_bar.open, perp_bar.high, perp_bar.close)
        for mark in marks:
            check_perp(mark)
        if entry_ms < event.time_ms <= exit_ms:
            payment = quantity * perp_bar.open * event.rate
            if not credit_funding:
                payment = min(D(0), payment)
            received += payment
            perp_cash += payment
            for mark in marks:
                check_perp(mark)
        if not terminal:
            equity.append(combined(spot_bar.close, perp_bar.close))

    spot_exit = spot[-1].open * (1 - slip)
    perp_exit = perp[-1].open * (1 + slip)
    # Spot has no reduce-only exemption; a price collapse can leave untradeable dust.
    if quantity * spot_exit < 10:
        raise ValueError("Rounded spot exit requires at least 10 USDC notional")
    spot_exit_fee = quantity * spot_exit * spot_rate
    perp_exit_fee = quantity * perp_exit * perp_rate
    spot_pnl = quantity * (spot_exit - spot_entry)
    perp_pnl = quantity * (perp_entry - perp_exit)
    perp_final_cash = perp_cash + perp_pnl - perp_exit_fee
    if perp_final_cash <= 0:
        raise ValueError("Perpetual exit cannot be paid from its independent cash")
    min_buffer = min(min_buffer, perp_final_cash)
    final_equity = perp_final_cash + quantity * spot_exit - spot_exit_fee
    fees += spot_exit_fee + perp_exit_fee
    basis_pnl = spot_pnl + perp_pnl
    reconciled = D(100) + basis_pnl + received - fees
    if abs(final_equity - reconciled) > D("1e-18"):
        raise ValueError("Carry cash ledgers do not reconcile to net P&L")
    if final_equity <= 0:
        raise ValueError("Insolvent combined carry account at exit")
    equity.append(final_equity)
    peak, drawdown = equity[0], D(0)
    for capital in equity:
        peak = max(peak, capital)
        drawdown = min(drawdown, (capital / peak - 1) * 100)
    return CarryResult(
        (final_equity / 100 - 1) * 100,
        drawdown,
        basis_pnl,
        spot_pnl,
        perp_pnl,
        received,
        fees,
        quantity,
        entry_ms,
        exit_ms,
        min_buffer,
        tuple(equity),
        final_equity,
    )
