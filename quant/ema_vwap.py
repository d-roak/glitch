"""Frozen historical BTC EMA(9)/UTC-session VWAP paper study."""

from __future__ import annotations

import hashlib
import json
import time
from collections.abc import Sequence
from decimal import Decimal
from pathlib import Path

from quant.data import HOUR_MS, Candle, Dataset, load_dataset, save_dataset
from quant.paper import BPS, Bracket, PaperResult, simulate
from quant.statistics import trade_statistics

D = Decimal
DAY = 24 * HOUR_MS
DAYS = 10
TRAIN_DAYS = 6
VALIDATION_DAYS = 2
EMA_PERIOD = 9
EMA_ALPHA = D(2) / (EMA_PERIOD + 1)
CANDIDATES_BPS = ((30, 20), (50, 25), (75, 35), (100, 50))
FINALISTS = 2
FEE_BPS = D("4.5")
SLIPPAGE_BPS = D(2)
INITIAL_USDC = D(1000)
EXPOSURE = D(".25")
MIN_NOTIONAL = D(10)
SIZE_DECIMALS = 5


def signals(candles: Sequence[Candle]) -> tuple[int, ...]:
    """Compare EMA of closes to candle HLC3 weighted by UTC-session volume."""
    if not candles:
        return ()
    ema = candles[0].close
    session = -1
    volume = turnover = D(0)
    directions: list[int] = []
    for index, bar in enumerate(candles, 1):
        day = bar.start_ms // DAY
        if session != day:
            session, volume, turnover = day, D(0), D(0)
        ema += EMA_ALPHA * (bar.close - ema)
        volume += bar.volume
        turnover += (bar.high + bar.low + bar.close) * bar.volume
        if index < EMA_PERIOD or volume == 0:
            directions.append(0)
        else:
            ema_weighted = ema * 3 * volume
            directions.append(int(ema_weighted > turnover) - int(ema_weighted < turnover))
    return tuple(directions)


def _declaration(dataset: Dataset, digest: str) -> dict[str, object]:
    return {
        "schema_version": 1,
        "market": "Hyperliquid mainnet BTC perpetual",
        "interval": "3m",
        "start_ms": dataset.start_ms,
        "end_ms": dataset.end_ms,
        "dataset_sha256": digest,
        "code_sha256": {
            name: hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest()
            for name in ("ema_vwap.py", "data.py", "paper.py", "statistics.py")
        },
        "split_utc_days": [TRAIN_DAYS, VALIDATION_DAYS, DAYS - TRAIN_DAYS - VALIDATION_DAYS],
        "ema_period": EMA_PERIOD,
        "vwap_proxy": "UTC session cumulative HLC3 weighted by candle volume",
        "candidate_tp_sl_bps": CANDIDATES_BPS,
        "selection_rule": (
            f"top {FINALISTS} by training net return, then best validation net return; grid order breaks ties"
        ),
        "fee_bps_per_fill": FEE_BPS,
        "slippage_bps_per_fill": SLIPPAGE_BPS,
        "initial_usdc_per_split": INITIAL_USDC,
        "entry_equity_fraction": EXPOSURE,
        "minimum_notional_usdc": MIN_NOTIONAL,
        "size_decimals": SIZE_DECIMALS,
        "funding_method": "hourly funding at candle-open mark; intrabar funding precedes bracket fills",
        "classification": "historical_exploration",
        "live_eligible": False,
    }


def _artifact(path: Path, value: object, *, replay: bool) -> None:
    encoded = (json.dumps(value, default=str, sort_keys=True, indent=2, allow_nan=False) + "\n").encode()
    if replay:
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Missing regular artifact: {path.name}")
        with path.open("rb") as handle:
            if handle.read(len(encoded) + 1) != encoded:
                raise ValueError(f"Replay mismatch: {path.name}")
    else:
        with path.open("xb") as handle:
            handle.write(encoded)


def run_study(output: Path, *, cache: Path | None = None, replay: bool = False) -> dict[str, object]:
    """Freeze a current cached dataset or validate a saved study entirely offline."""
    if replay == (cache is not None):
        raise ValueError("Provide either a cached dataset or --replay")
    if any(path.is_symlink() for path in (output, *output.parents)):
        raise ValueError("Study directory cannot traverse symlinks")
    snapshot = output / "dataset.json"
    if replay and (snapshot.is_symlink() or not snapshot.is_file()):
        raise ValueError("Replay requires a regular cached dataset")
    dataset = load_dataset(snapshot if cache is None else cache)
    latest_midnight = time.time_ns() // 1_000_000 // DAY * DAY
    if (
        (dataset.network, dataset.coin, dataset.interval) != ("mainnet", "BTC", "3m")
        or dataset.end_ms % DAY
        or dataset.end_ms - dataset.start_ms != DAYS * DAY
        or dataset.end_ms > latest_midnight
        or (not replay and dataset.end_ms != latest_midnight)
    ):
        raise ValueError("Expected mainnet BTC 3m data for the latest ten completed UTC days")
    if any(bar.volume == 0 or bar.trades == 0 for bar in dataset.candles):
        raise ValueError("Cannot model fills on zero-volume or zero-trade candles")

    if not replay:
        output.mkdir()
        save_dataset(dataset, snapshot)
    with snapshot.open("rb") as handle:
        digest = hashlib.file_digest(handle, "sha256").hexdigest()
    declaration = _declaration(dataset, digest)
    _artifact(output / "declaration.json", declaration, replay=replay)

    bars_per_day = len(dataset.candles) // DAYS
    train_end = TRAIN_DAYS * bars_per_day
    validation_end = train_end + VALIDATION_DAYS * bars_per_day
    development = signals(dataset.candles[:validation_end])

    def evaluate(start: int, end: int, positions: Sequence[int], pair: tuple[int, int]) -> tuple[Decimal, object]:
        bars = dataset.candles[start:end]
        funding = tuple(event for event in dataset.funding if bars[0].start_ms <= event.time_ms < bars[-1].end_ms)
        result: PaperResult = simulate(
            bars,
            funding,
            positions,
            initial_usdc=INITIAL_USDC,
            exposure=EXPOSURE,
            min_notional=MIN_NOTIONAL,
            sz_decimals=SIZE_DECIMALS,
            fee_bps=FEE_BPS,
            slippage_bps=SLIPPAGE_BPS,
            bracket=Bracket(D(pair[0]) / BPS, D(pair[1]) / BPS),
        )
        stats = trade_statistics(result, bars, funding)
        return result.total_return, {
            "net_return_pct": stats.return_pct,
            "max_close_drawdown_pct": stats.drawdown_pct,
            "round_trips": stats.trades,
            "win_rate_pct": stats.win_rate_pct,
            "fees_usdc": stats.fees_usdc,
            "funding_paid_usdc": stats.funding_paid_usdc,
            "net_pnl_usdc": result.equity[-1] - INITIAL_USDC,
            "skipped_entries": result.skipped_entries,
        }

    trials = []
    for index, pair in enumerate(CANDIDATES_BPS):
        train, train_metrics = evaluate(0, train_end, development[:train_end], pair)
        validation, validation_metrics = evaluate(train_end, validation_end, development[train_end:], pair)
        trials.append(
            (index, train, validation, {"tp_sl_bps": pair, "train": train_metrics, "validation": validation_metrics})
        )
    finalists = sorted(trials, key=lambda trial: (-trial[1], trial[0]))[:FINALISTS]
    selected = CANDIDATES_BPS[min(finalists, key=lambda trial: (-trial[2], trial[0]))[0]]
    selection = {
        "trials": [trial[3] for trial in trials],
        "finalists_tp_sl_bps": [CANDIDATES_BPS[trial[0]] for trial in finalists],
        "selected_tp_sl_bps": selected,
    }
    _artifact(output / "selection.json", selection, replay=replay)

    # The selection is persisted (or verified on replay) before computing holdout signals or returns.
    holdout = signals(dataset.candles)[validation_end:]
    _, metrics = evaluate(validation_end, len(dataset.candles), holdout, selected)
    report = {"declaration": declaration, "selection": selection, "holdout": metrics, "live_eligible": False}
    _artifact(output / "report.json", report, replay=replay)
    return report
