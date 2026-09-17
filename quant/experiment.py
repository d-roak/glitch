"""Fixed candidate research with chronological selection and a sealed holdout."""

from __future__ import annotations

import hashlib
import json
from collections.abc import Sequence
from dataclasses import asdict
from decimal import Decimal
from pathlib import Path

from quant.data import Candle, Dataset, Funding, load_dataset, validate_dataset
from quant.paper import PaperResult, simulate
from quant.strategy import moving_average_signals

CANDIDATES = ("trend_8_32", "trend_16_64", "trend_24_96", "reversion_24_1pct", "reversion_48_2pct")
D = Decimal
BASE_FEE_BPS = D("4.5")
REPORT_VERSION = 3


def candidate_signals(candles: Sequence[Candle], candidate: str) -> tuple[float, ...]:
    if candidate not in CANDIDATES:
        raise ValueError(f"candidate must be one of {', '.join(CANDIDATES)}")
    if candidate.startswith("trend_"):
        _, fast, slow = candidate.split("_")
        return moving_average_signals(candles, fast_window=int(fast), slow_window=int(slow))
    window, threshold = (24, D("0.01")) if candidate == "reversion_24_1pct" else (48, D("0.02"))
    if len(candles) < window:
        raise ValueError("candidate requires enough candles for its lookback")
    signals: list[float] = []
    position = 0.0
    for i, candle in enumerate(candles):
        if i + 1 < window:
            signals.append(0.0)
            continue
        average = sum((bar.close for bar in candles[i + 1 - window : i + 1]), D(0)) / window
        deviation = candle.close / average - 1
        if position > 0 and deviation >= 0 or position < 0 and deviation <= 0:
            position = 0.0
        if position == 0:
            position = -1.0 if deviation > threshold else 1.0 if deviation < -threshold else 0.0
        signals.append(position)
    return tuple(signals)


def _funding(candles: Sequence[Candle], funding: Sequence[Funding]) -> tuple[Funding, ...]:
    return tuple(event for event in funding if candles[0].start_ms <= event.time_ms < candles[-1].end_ms)


def _metrics(result: PaperResult) -> dict[str, object]:
    return {
        "return_pct": str(result.total_return * 100),
        "max_drawdown_pct": str(result.max_drawdown * 100),
        "ending_usdc": str(result.equity[-1]),
        "fills": len(result.trades),
        "closed_positions": sum(trade.reduce_only for trade in result.trades),
        "fees_usdc": str(sum(trade.fee for trade in result.trades)),
        "funding_paid_usdc": str(result.funding_paid),
        "skipped_entries": result.skipped_entries,
    }


def evaluate(dataset: Dataset, *, sz_decimals: int, fee_bps: Decimal = BASE_FEE_BPS) -> dict[str, object]:
    """Select by validation return from candidates positive on training; inspect holdout once."""
    validate_dataset(dataset)
    if not fee_bps.is_finite() or not D(0) <= fee_bps < D(10000):
        raise ValueError("fee_bps must be finite and in [0, 10000)")
    if ":" in dataset.coin and fee_bps < D("9"):
        raise ValueError("RWA screen requires a conservative fee budget of at least 9 bps per fill")
    fee_stress_bps = max(fee_bps * (3 if ":" in dataset.coin else 2), D(27 if ":" in dataset.coin else 9))
    if fee_stress_bps + 2 >= 10000:
        raise ValueError("Expected stressed fee plus base slippage below 10000 bps")
    if dataset.interval != "1h":
        raise ValueError("experiment currently requires 1h candles")
    bars = dataset.candles
    if len(bars) < 500:
        raise ValueError("experiment requires at least 500 candles")
    if any(bar.volume == 0 or bar.trades == 0 for bar in bars):
        raise ValueError("Unobserved liquidity: zero-volume or zero-trade bars require a session-aware fill model")
    train_end, validation_end = len(bars) * 3 // 5, len(bars) * 4 // 5
    train_bars, validation_bars, holdout_bars = bars[:train_end], bars[train_end:validation_end], bars[validation_end:]

    def run(part: Sequence[Candle], signals: Sequence[float], slip: str = "2", fee: Decimal = fee_bps) -> PaperResult:
        return simulate(
            part,
            _funding(part, dataset.funding),
            signals,
            initial_usdc=D("100"),
            exposure=D("0.25"),
            sz_decimals=sz_decimals,
            fee_bps=fee,
            slippage_bps=D(slip),
            min_notional=D("10"),
        )

    selection: list[dict[str, object]] = []
    ranked: list[tuple[Decimal, str]] = []
    # Candidate signals computed only on the development range during selection.
    for candidate in CANDIDATES:
        signals = candidate_signals(bars[:validation_end], candidate)
        train = run(train_bars, signals[:train_end])
        validation = run(validation_bars, signals[train_end:validation_end])
        selection.append({"candidate": candidate, "training": _metrics(train), "validation": _metrics(validation)})
        if train.total_return > 0 and validation.total_return > 0:
            ranked.append((validation.total_return, candidate))
    selected = max(ranked)[1] if ranked else None
    # Absence of evidence is an explicit flat selection, not a forced losing winner.
    all_signals = candidate_signals(bars, selected) if selected else (0.0,) * len(bars)
    test_signals = all_signals[validation_end:]
    holdout = run(holdout_bars, test_signals)
    stressed = run(holdout_bars, test_signals, "10")
    fee_stressed = run(holdout_bars, test_signals, fee=fee_stress_bps)
    flat = run(holdout_bars, (0.0,) * len(holdout_bars))
    buy_hold = run(holdout_bars, (1.0,) * len(holdout_bars))
    midpoint = len(holdout_bars) // 2
    halves = (
        run(holdout_bars[:midpoint], test_signals[:midpoint]),
        run(holdout_bars[midpoint:], test_signals[midpoint:]),
    )
    reasons: list[str] = []
    if selected is None:
        reasons.append("No candidate had positive training and validation returns after costs.")
    if holdout.total_return <= 0:
        reasons.append("Selected holdout return did not beat flat cash.")
    if stressed.total_return <= 0:
        reasons.append("Holdout did not remain positive at 10 bps slippage per fill.")
    if fee_stressed.total_return <= 0:
        reasons.append("Holdout did not remain positive under higher fees at base slippage.")
    if any(half.total_return <= 0 for half in halves):
        reasons.append("Both independent holdout halves were not positive.")
    if sum(trade.reduce_only for trade in holdout.trades) < 30:
        reasons.append("Fewer than 30 closed holdout positions; insufficient trade evidence.")
    if holdout.max_drawdown < D("-0.05"):
        reasons.append("Holdout drawdown exceeded 5% of the simulated account.")
    return {
        "schema_version": REPORT_VERSION,
        "coin": dataset.coin,
        "network": dataset.network,
        "interval": dataset.interval,
        "range_ms": [dataset.start_ms, dataset.end_ms],
        "split_indices": [train_end, validation_end],
        "holdout_start_ms": holdout_bars[0].start_ms,
        "candidate_universe": list(CANDIDATES),
        "initial_usdc": "100",
        "exposure_fraction": "0.25",
        "fee_bps_per_fill": str(fee_bps),
        "slippage_bps_per_fill": "2",
        "stress_slippage_bps_per_fill": "10",
        "fee_stress_bps_per_fill": str(fee_stress_bps),
        "sz_decimals": sz_decimals,
        "min_entry_notional_usdc": "10",
        "selection": selection,
        "selected_candidate": selected,
        "holdout": _metrics(holdout),
        "stressed_holdout": _metrics(stressed),
        "fee_stressed_holdout": _metrics(fee_stressed),
        "holdout_halves": [_metrics(half) for half in halves],
        "baselines": {"flat": _metrics(flat), "buy_and_hold_25pct": _metrics(buy_hold)},
        "decision": "forward_paper_candidate" if not reasons else "no_edge_demonstrated",
        "reasons": reasons,
        "live_eligible": False,
        "equity_usdc": [str(value) for value in holdout.equity],
        "trades": [asdict(trade) for trade in holdout.trades],
        "limitations": [
            "Bar-based fills are simulated; queue, spread jumps, latency and liquidation are not modeled.",
            "Funding uses the containing bar open as a mark approximation.",
            "Each segment exits at its last covered open after boundary funding; terminal entries are suppressed.",
            "Past minimum order value and lot precision are approximated with current metadata.",
            "No live account balance, fees, fills or forward observations are included.",
            "Do not rerun selection against the same holdout after observing these results.",
        ],
    }


def write_experiment(
    dataset_path: Path, output: Path, *, sz_decimals: int, fee_bps: Decimal = BASE_FEE_BPS
) -> dict[str, object]:
    digest = hashlib.sha256(dataset_path.read_bytes()).hexdigest()
    report = evaluate(load_dataset(dataset_path), sz_decimals=sz_decimals, fee_bps=fee_bps)
    report["dataset_sha256"] = digest
    report["dataset_file"] = dataset_path.name
    with output.open("x", encoding="utf-8") as handle:
        handle.write(json.dumps(report, default=str, indent=2, allow_nan=False) + "\n")
    return report
