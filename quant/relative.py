"""Frozen log-residual pair research; no exchange orders or wallet access."""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import asdict, dataclass, replace
from decimal import ROUND_DOWN, Decimal
from statistics import fmean
from typing import Literal

from quant.data import HOUR_MS, Candle, Dataset, validate_dataset

D = Decimal
BPS = D(10000)


@dataclass(frozen=True)
class PairModel:
    intercept: float
    beta: float
    residual_mean: float
    residual_std: float
    phi: float
    half_life_bars: float


@dataclass(frozen=True)
class PairFill:
    timestamp_ms: int
    coin: str
    signed_quantity: Decimal
    price: Decimal
    fee: Decimal
    reduce_only: bool


@dataclass(frozen=True)
class PairRoundTrip:
    entry_ms: int
    exit_ms: int
    net_pnl_usdc: Decimal
    fees_usdc: Decimal
    funding_paid_usdc: Decimal
    exit_reason: str


@dataclass(frozen=True)
class PairResult:
    equity: tuple[Decimal, ...]
    fills: tuple[PairFill, ...]
    round_trips: tuple[PairRoundTrip, ...]
    funding_paid: Decimal
    skipped_entries: int
    relationship_broken: bool


def simulate_pair(
    left: Dataset,
    right: Dataset,
    model: PairModel,
    *,
    left_sz_decimals: int,
    right_sz_decimals: int,
    fee_bps: Decimal,
    slippage_bps: Decimal = Decimal(2),
    delay_bars: int = 1,
    control: Literal["strategy", "long", "short", "flat"] = "strategy",
    credit_funding: bool = True,
) -> PairResult:
    """Shared 100 USDC account, fixed quantities, 50% entry gross, no leverage.

    Both legs fill at delayed opens with taker costs. This deliberately does not
    simulate passive orders or claim that real paired execution is atomic.
    """
    _validate_pair(left, right)
    _validate_model(model)
    for precision in (left_sz_decimals, right_sz_decimals):
        if type(precision) is not int or not 0 <= precision <= 6:
            raise ValueError("Pair size precision must be an integer in [0, 6]")
    for cost in (fee_bps, slippage_bps):
        if not cost.is_finite() or not 0 <= cost < BPS:
            raise ValueError("Pair costs must be finite and in [0, 10000)")
    if fee_bps + slippage_bps >= BPS:
        raise ValueError("Combined pair costs must be below 10000 bps")
    if type(delay_bars) is not int or delay_bars not in (1, 2):
        raise ValueError("delay_bars must be 1 (next open) or 2 (extra bar stress)")
    if control not in ("strategy", "long", "short", "flat") or type(credit_funding) is not bool:
        raise ValueError("Expected strategy/long/short/flat control and boolean credit_funding")
    datasets = (left, right)
    lots = (D(1).scaleb(-left_sz_decimals), D(1).scaleb(-right_sz_decimals))
    beta, fee_rate, slip_rate = D(str(model.beta)), fee_bps / BPS, slippage_bps / BPS
    balance = D(100)
    position = [D(0), D(0)]
    entry_price = [D(0), D(0)]
    equity = [balance]
    fills: list[PairFill] = []
    round_trips: list[PairRoundTrip] = []
    funding_paid = D(0)
    entry_balance = balance
    entry_funding = D(0)
    entry_fee = D(0)
    entry_index = -1
    entry_ms = 0
    skipped = 0
    pending: tuple[int, int, str] | None = None
    broken = False
    events = sorted((event.time_ms, leg, event.rate) for leg, data in enumerate(datasets) for event in data.funding)
    event_index = 0

    def capital(marks: tuple[Decimal, Decimal]) -> Decimal:
        value = balance + sum((position[leg] * (marks[leg] - entry_price[leg]) for leg in (0, 1)), D(0))
        if not value.is_finite() or value <= 0:
            raise ValueError("Insolvent paired paper account; simulation rejected")
        return value

    def settle(leg: int, rate: Decimal, marks: tuple[Decimal, Decimal]) -> None:
        nonlocal balance, funding_paid
        payment = position[leg] * marks[leg] * rate
        if not credit_funding:
            payment = max(D(0), payment)
        balance -= payment
        funding_paid += payment
        capital(marks)

    def execute(direction: int, marks: tuple[Decimal, Decimal], timestamp: int, index: int, reason: str) -> None:
        nonlocal balance, entry_balance, entry_funding, entry_fee, entry_index, entry_ms, skipped
        if direction == 0:
            if not position[0]:
                raise ValueError("Cannot close a flat pair")
            exit_fee = D(0)
            for leg in (0, 1):
                signed = -position[leg]
                price = marks[leg] * (1 + (1 if signed > 0 else -1) * slip_rate)
                fee = abs(signed) * price * fee_rate
                balance += position[leg] * (price - entry_price[leg]) - fee
                exit_fee += fee
                fills.append(PairFill(timestamp, datasets[leg].coin, signed, price, fee, True))
                position[leg] = D(0)
            round_trips.append(
                PairRoundTrip(
                    entry_ms,
                    timestamp,
                    balance - entry_balance,
                    entry_fee + exit_fee,
                    funding_paid - entry_funding,
                    reason,
                )
            )
        else:
            if position[0]:
                raise ValueError("Cannot add to an existing pair")
            prices = (marks[0] * (1 + direction * slip_rate), marks[1] * (1 - direction * slip_rate))
            gross = balance * D("0.5") / (1 + fee_rate)
            weights = (D(1) / (1 + beta), beta / (1 + beta))
            quantities = tuple(
                (gross * weights[leg] / prices[leg]).quantize(lots[leg], rounding=ROUND_DOWN) for leg in (0, 1)
            )
            notionals = tuple(quantities[leg] * prices[leg] for leg in (0, 1))
            if min(notionals) < 10 or abs(notionals[1] / notionals[0] / beta - 1) > D("0.05"):
                skipped += 1
                return
            entry_balance, entry_funding, entry_fee = balance, funding_paid, D(0)
            entry_index, entry_ms = index, timestamp
            for leg in (0, 1):
                position[leg] = quantities[leg] * direction * (1 if leg == 0 else -1)
                entry_price[leg] = prices[leg]
                fee = notionals[leg] * fee_rate
                balance -= fee
                entry_fee += fee
                fills.append(PairFill(timestamp, datasets[leg].coin, position[leg], prices[leg], fee, False))
        capital(marks)

    for index, bars in enumerate(zip(left.candles, right.candles, strict=True)):
        timestamp = bars[0].start_ms
        marks = (bars[0].open, bars[1].open)
        capital(marks)
        while event_index < len(events) and events[event_index][0] == timestamp:
            _, leg, rate = events[event_index]
            settle(leg, rate, marks)
            event_index += 1
        # Flatten before the uncovered next-hour boundary. No terminal entries.
        if index == len(left.candles) - 1:
            pending = None
            if position[0]:
                execute(0, marks, timestamp, index, "end_of_sample")
        if pending is not None and pending[0] == index:
            _, direction, reason = pending
            execute(direction, marks, timestamp, index, reason)
            pending = None
        extremes = tuple(bars[leg].low if position[leg] >= 0 else bars[leg].high for leg in (0, 1))
        capital((extremes[0], extremes[1]))
        while event_index < len(events) and events[event_index][0] < bars[0].end_ms:
            _, leg, rate = events[event_index]
            settle(leg, rate, marks)
            event_index += 1
            capital((extremes[0], extremes[1]))
        closes = (bars[0].close, bars[1].close)
        zscore = pair_zscore(*closes, model)
        if control == "strategy" and abs(zscore) >= 4:
            broken = True
            if pending is not None:
                pending = (pending[0], 0, "relationship_break") if position[0] else None
        if pending is None and index + delay_bars < len(left.candles) - 1:
            if position[0] and control == "strategy":
                convergence = zscore >= -0.5 if position[0] > 0 else zscore <= 0.5
                reason = ""
                if abs(zscore) >= 4:
                    reason, broken = "relationship_break", True
                elif convergence:
                    reason = "convergence"
                elif index - entry_index + 1 >= 12:
                    reason = "time_limit"
                if reason:
                    pending = (index + delay_bars, 0, reason)
            elif not position[0] and not broken and control != "flat":
                expected_bps = D(str(max(0, abs(zscore) - 0.5) * model.residual_std)) / (1 + beta) * BPS
                if control in ("long", "short"):
                    if not fills:
                        pending = (index + delay_bars, 1 if control == "long" else -1, "control")
                elif 2 <= abs(zscore) < 4 and expected_bps > 2 * (fee_bps + slippage_bps) + 2:
                    pending = (index + delay_bars, -1 if zscore > 0 else 1, "residual_entry")
        equity.append(capital(closes))
    if abs(sum((trade.net_pnl_usdc for trade in round_trips), D(0)) - (equity[-1] - 100)) > D("1e-18"):
        raise ValueError("Paired round-trip ledger does not reconcile to account equity")
    return PairResult(tuple(equity), tuple(fills), tuple(round_trips), funding_paid, skipped, broken)


def _validate_pair(left: Dataset, right: Dataset) -> None:
    for data in (left, right):
        validate_dataset(data)
        if data.interval != "5m":
            raise ValueError("Relative-value research requires 5m candles")
        if any(bar.volume == 0 or bar.trades == 0 for bar in data.candles):
            raise ValueError("Zero-volume or zero-trade candles require a session-aware fill model")
    if left.coin == right.coin:
        raise ValueError("Expected distinct pair symbols")
    if (left.network, left.start_ms, left.end_ms) != (right.network, right.start_ms, right.end_ms):
        raise ValueError("Pair datasets must have aligned network and windows")


def evaluate_pair(
    left: Dataset,
    right: Dataset,
    *,
    left_sz_decimals: int,
    right_sz_decimals: int,
    fee_bps: Decimal,
) -> dict[str, object]:
    """Fit once, then inspect both chronological segments without model selection."""
    _validate_pair(left, right)
    for precision in (left_sz_decimals, right_sz_decimals):
        if type(precision) is not int or not 0 <= precision <= 6:
            raise ValueError("Pair size precision must be an integer in [0, 6]")
    floor = D(9) if any(":" in data.coin for data in (left, right)) else D("4.5")
    if not fee_bps.is_finite() or not floor <= fee_bps < 4999:
        raise ValueError(f"Pair research fee budget must be in [{floor}, 4999) bps")
    hours = (left.end_ms - left.start_ms) // HOUR_MS
    if hours < 120:
        raise ValueError("Pair research requires at least 120 hours of 5m candles")
    train_end, validation_end = (hours * 3 // 5) * 12, (hours * 4 // 5) * 12
    report: dict[str, object] = {
        "schema_version": 1,
        "pair": [left.coin, right.coin],
        "range_ms": [left.start_ms, left.end_ms],
        "split_indices": [train_end, validation_end],
        "training_end_ms": left.candles[train_end - 1].end_ms,
        "holdout_start_ms": left.candles[validation_end].start_ms,
        "model": None,
        "model_rejections": [],
        "fee_bps_per_fill": str(fee_bps),
        "slippage_bps_per_fill": "2",
        "initial_usdc_per_independent_pair": "100",
        "initial_gross_exposure_fraction": "0.5",
        "min_entry_notional_per_leg_usdc": "10",
        "validation": None,
        "holdout": None,
        "fee_stress": None,
        "slippage_stress": None,
        "delay_stress": None,
        "funding_stress": None,
        "baselines": None,
        "decision": "model_rejected",
        "reasons": [],
        "live_eligible": False,
        "limitations": [
            "Exploratory historical screen, not prospective evidence or an HFT fill simulation.",
            "AR(1) half-life is a diagnostic, not a cointegration test or proof of stationarity.",
            "Both legs fill together at delayed candle opens; real leg, queue and partial-fill risks are absent.",
            "Funding marks use candle opens; current lot precision approximates historical precision.",
            "RWA oracle pricing-session states are unknown. No live RWA eligibility.",
            "Five-minute bars cannot resolve sub-second execution-delay sensitivity.",
            "No pair selection or parameter search; all fixed-pair results must be retained.",
            "Each pair has an independent paper account; returns cannot be summed as a portfolio.",
            "Breakdown exits use candle closes and delayed execution, not intrabar stop guarantees.",
            "Terminal liquidation uses the last covered candle open to avoid an uncovered funding boundary.",
            "Drawdown is measured at candle closes; maintenance margin and liquidation are not modeled.",
        ],
    }
    try:
        model = fit_pair(left.candles[:train_end], right.candles[:train_end])
    except ValueError as error:
        report["model_rejections"] = [str(error)]
        report["reasons"] = ["Training relationship failed the predeclared model gates."]
        return report
    report["model"] = asdict(model)

    def segment(dataset: Dataset, start: int, end: int) -> Dataset:
        bars = dataset.candles[start:end]
        return replace(
            dataset,
            start_ms=bars[0].start_ms,
            end_ms=bars[-1].end_ms,
            candles=bars,
            funding=tuple(event for event in dataset.funding if bars[0].start_ms <= event.time_ms < bars[-1].end_ms),
        )

    def run(
        start: int,
        end: int,
        *,
        fee: Decimal = fee_bps,
        slip: Decimal = Decimal(2),
        delay: int = 1,
        control: Literal["strategy", "long", "short", "flat"] = "strategy",
        credit: bool = True,
    ) -> PairResult:
        return simulate_pair(
            segment(left, start, end),
            segment(right, start, end),
            model,
            left_sz_decimals=left_sz_decimals,
            right_sz_decimals=right_sz_decimals,
            fee_bps=fee,
            slippage_bps=slip,
            delay_bars=delay,
            control=control,
            credit_funding=credit,
        )

    validation = run(train_end, validation_end)
    end = len(left.candles)
    holdout = run(validation_end, end)
    stressed = {
        "fee_stress": run(validation_end, end, fee=fee_bps * 2),
        "slippage_stress": run(validation_end, end, slip=D(10)),
        "delay_stress": run(validation_end, end, delay=2),
        "funding_stress": run(validation_end, end, credit=False),
    }
    controls: tuple[Literal["flat", "long", "short"], ...] = ("flat", "long", "short")
    baselines = {name: _metrics(run(validation_end, end, control=name)) for name in controls}
    report.update(
        {
            "validation": _metrics(validation),
            "holdout": _metrics(holdout),
            "baselines": baselines,
            **{name: _metrics(result) for name, result in stressed.items()},
        }
    )
    reasons = []
    if validation.equity[-1] <= 100 or holdout.equity[-1] <= 100:
        reasons.append("Validation and holdout did not both beat flat cash after costs.")
    if any(result.equity[-1] <= 100 for result in stressed.values()):
        reasons.append("Holdout did not stay positive in every predeclared stress case.")
    if len(holdout.round_trips) < 30:
        reasons.append("Fewer than 30 closed holdout pairs; insufficient trade evidence.")
    if _drawdown(holdout.equity) < D("-0.05"):
        reasons.append("Holdout close-to-close drawdown exceeded 5%.")
    report["reasons"] = reasons
    report["decision"] = "no_edge_demonstrated" if reasons else "requires_forward_evidence"
    return report


def _drawdown(equity: Sequence[Decimal]) -> Decimal:
    peak, worst = equity[0], D(0)
    for value in equity:
        peak = max(peak, value)
        worst = min(worst, value / peak - 1)
    return worst


def _metrics(result: PairResult) -> dict[str, object]:
    pnls = [trade.net_pnl_usdc for trade in result.round_trips]
    gains, losses = sum((value for value in pnls if value > 0), D(0)), sum((value for value in pnls if value < 0), D(0))
    count, wins = len(pnls), sum(value > 0 for value in pnls)
    return {
        "ending_usdc": str(result.equity[-1]),
        "return_pct": str(result.equity[-1] - 100),
        "max_drawdown_pct": str(_drawdown(result.equity) * 100),
        "closed_pairs": count,
        "fills": len(result.fills),
        "win_rate_pct": str(D(wins) / count * 100) if count else None,
        "profit_factor": str(gains / -losses) if losses else None,
        "average_net_pnl_usdc": str(sum(pnls, D(0)) / count) if count else None,
        "fees_usdc": str(sum((fill.fee for fill in result.fills), D(0))),
        "funding_paid_usdc": str(result.funding_paid),
        "skipped_entries": result.skipped_entries,
        "relationship_broken": result.relationship_broken,
        "equity_usdc": [str(value) for value in result.equity],
        "round_trips": [
            {
                **asdict(trade),
                "net_pnl_usdc": str(trade.net_pnl_usdc),
                "fees_usdc": str(trade.fees_usdc),
                "funding_paid_usdc": str(trade.funding_paid_usdc),
            }
            for trade in result.round_trips
        ],
        "fill_ledger": [
            {
                **asdict(fill),
                "signed_quantity": str(fill.signed_quantity),
                "price": str(fill.price),
                "fee": str(fill.fee),
            }
            for fill in result.fills
        ],
    }


def fit_pair(left: Sequence[Candle], right: Sequence[Candle]) -> PairModel:
    if len(left) != len(right) or len(left) < 120:
        raise ValueError("Expected at least 120 aligned training candles per leg")
    if any((a.start_ms, a.end_ms) != (b.start_ms, b.end_ms) for a, b in zip(left, right, strict=True)):
        raise ValueError("Expected aligned training timestamps")
    x = [_log_price(bar.close) for bar in right]
    y = [_log_price(bar.close) for bar in left]
    x_mean, y_mean = fmean(x), fmean(y)
    variance = sum((value - x_mean) ** 2 for value in x)
    if variance <= 1e-12:
        raise ValueError("Training regressor has insufficient log-price variance")
    beta = sum((a - x_mean) * (b - y_mean) for a, b in zip(x, y, strict=True)) / variance
    intercept = y_mean - beta * x_mean
    residual = [a - intercept - beta * b for a, b in zip(y, x, strict=True)]
    mean = fmean(residual)
    std = math.sqrt(sum((value - mean) ** 2 for value in residual) / (len(residual) - 1))
    previous_mean, next_mean = fmean(residual[:-1]), fmean(residual[1:])
    lag_variance = sum((value - previous_mean) ** 2 for value in residual[:-1])
    if std <= 1e-8 or lag_variance <= 1e-12:
        raise ValueError("Training residual has insufficient variance")
    phi = (
        sum((a - previous_mean) * (b - next_mean) for a, b in zip(residual[:-1], residual[1:], strict=True))
        / lag_variance
    )
    if not 0 < phi < 1:
        raise ValueError(f"Training residual AR(1) coefficient must be in (0, 1); observed {phi:.8g}")
    model = PairModel(intercept, beta, mean, std, phi, -math.log(2) / math.log(phi))
    _validate_model(model)
    return model


def pair_zscore(left_price: Decimal, right_price: Decimal, model: PairModel) -> float:
    _validate_model(model)
    result = _log_price(left_price) - model.intercept - model.beta * _log_price(right_price) - model.residual_mean
    return result / model.residual_std


def _log_price(price: Decimal) -> float:
    if not price.is_finite() or price <= 0:
        raise ValueError("Expected finite positive pair prices")
    result = float(price.ln())
    if not math.isfinite(result):
        raise ValueError("Pair log-price exceeds statistical numeric range")
    return result


def _validate_model(model: PairModel) -> None:
    if not all(
        math.isfinite(value)
        for value in (
            model.intercept,
            model.beta,
            model.residual_mean,
            model.residual_std,
            model.phi,
            model.half_life_bars,
        )
    ):
        raise ValueError("Pair model coefficients must be finite")
    if not 0.25 <= model.beta <= 4:
        raise ValueError(f"Training hedge beta must be in [0.25, 4]; observed {model.beta:.8g}")
    if model.residual_std <= 1e-8 or not 0 < model.phi < 1:
        raise ValueError("Expected positive residual variance and AR(1) coefficient in (0, 1)")
    if not 1 <= model.half_life_bars <= 12:
        raise ValueError(
            "Training residual half-life must be between 1 and 12 five-minute bars; "
            f"observed {model.half_life_bars:.8g}"
        )
