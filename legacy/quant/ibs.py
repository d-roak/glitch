"""Offline daily BTC/ETH/SOL internal-bar-strength reversal."""

from __future__ import annotations

import hashlib
import time
from collections.abc import Mapping, Sequence
from dataclasses import asdict, dataclass, replace
from decimal import ROUND_DOWN, Decimal
from pathlib import Path

from quant import data
from quant.batch import Block, consistency_reasons
from quant.carry_experiment import _bytes, _encode, _hash
from quant.data import Dataset
from quant.pair_experiment import _precision
from quant.paper import PaperResult, simulate
from quant.statistics import Statistics, trade_statistics

D = Decimal
DAY = 24 * data.HOUR_MS
COINS = ("BTC", "ETH", "SOL")
FILES = {coin: f"datasets/{coin.lower()}-initial-4800h.json" for coin in COINS}
METADATA = "reports/pairs-001/native-metadata.json"
SOURCE = "https://arxiv.org/html/2306.12434"
FLAGS = {"live_eligible": False, "consistent_return_demonstrated": False}
CLASSIFICATION = "adaptive_crypto_extension_on_previously_inspected_history_not_untouched_holdout"


@dataclass(frozen=True)
class DailyPair:
    decision_ms: int
    entry_ms: int
    exit_ms: int
    ibs: dict[str, Decimal | None]
    long_coin: str | None
    short_coin: str | None
    status: str
    net_pnl_usdc: Decimal | None
    long_quantity: Decimal | None
    short_quantity: Decimal | None


@dataclass(frozen=True)
class IBSRun:
    statistics: Statistics
    equity: tuple[Decimal, ...]
    days: tuple[DailyPair, ...]
    leading_omitted_hours: int
    trailing_omitted_hours: int


def simulate_ibs(
    datasets: Mapping[str, Dataset], precisions: Mapping[str, int], *, stress: bool = False, delay_hours: int = 0
) -> IBSRun:
    """Two independent collateral sleeves, merged only after both daily exits."""
    _validate(datasets, precisions)
    if type(stress) is not bool or type(delay_hours) is not int or delay_hours not in (0, 1):
        raise ValueError("Expected boolean stress and delay_hours in {0, 1}")
    reference = datasets["BTC"]
    first = (reference.start_ms + DAY + DAY - 1) // DAY * DAY
    decisions = range(first, reference.end_ms - DAY - delay_hours * data.HOUR_MS, DAY)
    equity, pnls, days = [D(100)], [], []
    fees = funding = D(0)
    for decision in decisions:
        entry = decision + delay_hours * data.HOUR_MS
        exit_ms = entry + DAY
        ranks = _ranks(datasets, decision)
        record = DailyPair(decision, entry, exit_ms, ranks, None, None, "flat_zero_range", None, None, None)
        if any(value is None for value in ranks.values()):
            days.append(record)
            continue
        values = {coin: value for coin, value in ranks.items() if value is not None}
        longs = [coin for coin, value in values.items() if value == min(values.values())]
        shorts = [coin for coin, value in values.items() if value == max(values.values())]
        if len(longs) != 1 or len(shorts) != 1:
            days.append(replace(record, status="flat_tied_extreme"))
            continue
        long, short = longs[0], shorts[0]
        index = (entry - reference.start_ms) // data.HOUR_MS
        capital = equity[-1]
        fee, slip = D(9 if stress else "4.5"), D(10 if stress else 2)
        prices = [
            datasets[coin].candles[index].open * (1 + side * slip / 10000) for coin, side in ((long, 1), (short, -1))
        ]
        quantities = [
            (capital / 4 / (price * (1 + fee / 10000))).quantize(D(1).scaleb(-precisions[coin]), rounding=ROUND_DOWN)
            for coin, price in zip((long, short), prices, strict=True)
        ]
        notionals = [quantity * price for quantity, price in zip(quantities, prices, strict=True)]
        record = replace(
            record, long_coin=long, short_coin=short, long_quantity=quantities[0], short_quantity=quantities[1]
        )
        if min(notionals) < 10:
            days.append(replace(record, status="skipped_both_minimum"))
            continue
        if abs(notionals[0] - notionals[1]) / max(notionals) > D(".05"):
            days.append(replace(record, status="skipped_both_imbalance"))
            continue
        legs: list[PaperResult] = []
        for coin, side, quantity in zip((long, short), (1, -1), quantities, strict=True):
            segment = _slice(datasets[coin], index - 1, index + 25)
            result = simulate(
                segment.candles,
                segment.funding,
                (float(side),) * 26,
                initial_usdc=capital / 2,
                exposure=D(".5"),
                sz_decimals=precisions[coin],
                fee_bps=fee,
                slippage_bps=slip,
                credit_funding=not stress,
            )
            if (
                len(result.trades) != 2
                or result.skipped_entries
                or result.trades[0].quantity != quantity
                or (result.trades[0].timestamp_ms, result.trades[1].timestamp_ms) != (entry, exit_ms)
            ):
                raise ValueError("Daily pair did not execute both declared entry and exit fills")
            trade_statistics(result, segment.candles, segment.funding, credit_funding=not stress)
            legs.append(result)
        # Discard the flat preceding bar: it overlaps the preceding day's holding period.
        equity.extend(left + right for left, right in zip(legs[0].equity[2:], legs[1].equity[2:], strict=True))
        pnl = equity[-1] - capital
        pnls.append(pnl)
        fees += sum((trade.fee for leg in legs for trade in leg.trades), D(0))
        funding += sum((leg.funding_paid for leg in legs), D(0))
        days.append(replace(record, status="traded", net_pnl_usdc=pnl))
    leading = (days[0].entry_ms - reference.start_ms) // data.HOUR_MS if days else len(reference.candles)
    trailing = (reference.end_ms - days[-1].exit_ms) // data.HOUR_MS if days else 0
    return IBSRun(_statistics(equity, pnls, fees, funding), tuple(equity), tuple(days), leading, trailing)


def _validate(datasets: Mapping[str, Dataset], precisions: Mapping[str, int]) -> None:
    if set(datasets) != set(COINS) or set(precisions) != set(COINS):
        raise ValueError("IBS requires exactly BTC, ETH and SOL datasets and precisions")
    windows = set()
    now = time.time_ns() // 1_000_000
    for coin, dataset in datasets.items():
        data.validate_dataset(dataset)
        if (dataset.coin, dataset.network, dataset.interval) != (coin, "mainnet", "1h"):
            raise ValueError("IBS requires correctly labeled mainnet hourly datasets")
        if dataset.end_ms > now // data.HOUR_MS * data.HOUR_MS or dataset.fetched_at_ms > now:
            raise ValueError("IBS history contains future timestamps or an incomplete UTC hour")
        if any(bar.volume <= 0 or bar.trades <= 0 for bar in dataset.candles):
            raise ValueError("IBS requires observed active volume and trades in every candle")
        if type(precisions[coin]) is not int or not 0 <= precisions[coin] <= 6:
            raise ValueError("IBS native precision must be an integer in [0, 6]")
        windows.add((dataset.start_ms, dataset.end_ms))
    if len(windows) != 1:
        raise ValueError("IBS datasets must share exactly the same hourly window")


def _slice(dataset: Dataset, start: int, end: int) -> Dataset:
    bars = dataset.candles[start:end]
    return replace(
        dataset,
        start_ms=bars[0].start_ms,
        end_ms=bars[-1].end_ms,
        candles=bars,
        funding=tuple(event for event in dataset.funding if bars[0].start_ms <= event.time_ms < bars[-1].end_ms),
    )


def _ranks(datasets: Mapping[str, Dataset], decision: int) -> dict[str, Decimal | None]:
    ranks = {}
    for coin, dataset in datasets.items():
        start = (decision - DAY - dataset.start_ms) // data.HOUR_MS
        bars = dataset.candles[start : start + 24]
        low, high = min(bar.low for bar in bars), max(bar.high for bar in bars)
        ranks[coin] = (bars[-1].close - low) / (high - low) if high > low else None
    return ranks


def _statistics(equity: Sequence[Decimal], pnls: Sequence[Decimal], fees: Decimal, funding: Decimal) -> Statistics:
    if abs(sum(pnls, D(0)) - (equity[-1] - equity[0])) > D("1e-18"):
        raise ValueError("Paired daily PnL does not reconcile to shared equity")
    peak, drawdown = equity[0], D(0)
    for value in equity:
        peak = max(peak, value)
        drawdown = min(drawdown, value / peak - 1)
    gains, losses = [value for value in pnls if value > 0], [value for value in pnls if value < 0]
    count = len(pnls)
    rate = D(len(gains)) / count if count else None
    lower = None
    if rate is not None:
        z = D("1.96")
        center = rate + z * z / (2 * count)
        radius = z * (rate * (1 - rate) / count + z * z / (4 * count * count)).sqrt()
        lower = max(D(0), (center - radius) / (1 + z * z / count)) * 100
    streak = worst = 0
    for pnl in pnls:
        streak = streak + 1 if pnl < 0 else 0
        worst = max(worst, streak)
    return Statistics(
        (equity[-1] / equity[0] - 1) * 100,
        drawdown * 100,
        count,
        rate * 100 if rate is not None else None,
        lower,
        sum(gains, D(0)) / -sum(losses, D(0)) if losses else None,
        sum(gains, D(0)) / len(gains) if gains else None,
        sum(losses, D(0)) / len(losses) if losses else None,
        min(pnls) if pnls else None,
        worst,
        fees,
        funding,
        tuple(pnls),
    )


def evaluate_ibs(datasets: Mapping[str, Dataset], precisions: Mapping[str, int]) -> dict[str, object]:
    _validate(datasets, precisions)
    if any(len(dataset.candles) != 4800 for dataset in datasets.values()):
        raise ValueError("IBS study requires exactly 4800 cached hourly candles per asset")
    base, stress = simulate_ibs(datasets, precisions), simulate_ibs(datasets, precisions, stress=True)
    delay = simulate_ibs(datasets, precisions, delay_hours=1)
    blocks, details = [], []
    for start in range(0, 4800, 960):
        subset = {coin: _slice(dataset, start, start + 960) for coin, dataset in datasets.items()}
        block_base, block_stress = simulate_ibs(subset, precisions), simulate_ibs(subset, precisions, stress=True)
        reference = subset["BTC"]
        blocks.append(Block(reference.start_ms, reference.end_ms, block_base.statistics, block_stress.statistics))
        details.append(
            {
                "start_ms": reference.start_ms,
                "end_ms": reference.end_ms,
                "base": asdict(block_base),
                "stress": asdict(block_stress),
            }
        )
    reasons = list(consistency_reasons(base.statistics, stress.statistics, tuple(blocks)))
    if delay.statistics.return_pct <= 0:
        reasons.append("One-hour delayed base return is not positive")
    return {
        "status": "rejected" if reasons else "historical_lead_only",
        "reasons": reasons,
        "base": asdict(base),
        "stress": asdict(stress),
        "delay": asdict(delay),
        "blocks": details,
        **FLAGS,
    }


def _regular_path(path: Path) -> None:
    if any(parent.is_symlink() for parent in (path, *path.parents)):
        raise ValueError("IBS paths must not contain symlinks")


def _inputs(data_root: Path) -> dict[str, str | None]:
    hashes = {}
    for name in (*FILES.values(), METADATA):
        path = data_root / name
        _regular_path(path)
        hashes[name] = _hash(path) if path.exists() else None
    return hashes


def _prepare(data_root: Path) -> tuple[dict[str, Dataset], dict[str, int], str | None]:
    try:
        metadata = _precision(data._decode(_bytes(data_root / METADATA)), "native")
        if not set(COINS) <= set(metadata):
            raise ValueError("IBS requires active USDC BTC, ETH and SOL native metadata")
        datasets = {}
        for coin, name in FILES.items():
            _bytes(data_root / name)
            datasets[coin] = data.load_dataset(data_root / name)
        precisions = {coin: metadata[coin] for coin in COINS}
        _validate(datasets, precisions)
        if any(len(dataset.candles) != 4800 for dataset in datasets.values()):
            raise ValueError("IBS requires exactly 4800 cached hourly candles per asset")
    except ValueError as error:
        return {}, {}, str(error)
    return datasets, precisions, None


def _declaration(data_root: Path, precisions: dict[str, int], error: str | None) -> str:
    source = {"url": SOURCE, "adaptation": "ETF_IBS_ranking_to_fixed_BTC_ETH_SOL_UTC_next_open_after_costs"}
    return _encode(
        {
            "schema_version": 1,
            "source": source,
            "source_declaration_sha256": hashlib.sha256(_encode(source).encode()).hexdigest(),
            "source_digest_scope": "local_URL_and_adaptation_not_archived_webpage_body",
            "code_sha256": {
                name: _hash(Path(__file__).with_name(name))
                for name in (
                    "ibs.py",
                    "paper.py",
                    "statistics.py",
                    "batch.py",
                    "data.py",
                    "pair_experiment.py",
                    "carry_experiment.py",
                    "carry_data.py",
                    "public_http.py",
                    "experiment.py",
                )
            },
            "inputs": _inputs(data_root),
            "input_error": error,
            "precisions": precisions,
            "basket": COINS,
            "classification": CLASSIFICATION,
            "request_attempts": 0,
            "ranking": "prior_complete_UTC_day_(close-low)/(high-low)_unique_min_long_unique_max_short",
            "flat": "any_zero_range_or_tied_extreme",
            "entry_UTC_hour": 0,
            "hold_hours": 24,
            "delay_hours": 1,
            "initial_usdc": "100",
            "sleeve_fraction": "0.5",
            "sleeve_exposure": "0.5",
            "capital": "independent_sleeves_intraday_merge_realized_cash_after_both_exits",
            "rounding": "down_to_cached_native_lot",
            "minimum_notional_usdc": "10_each_leg",
            "imbalance": "skip_both_if_abs_long_minus_short_divided_by_larger_notional_exceeds_0.05",
            "fees_slippage_bps": {"base": ["4.5", "2"], "stress": ["9", "10"]},
            "funding": "actual_rates_candle_open_oracle_proxy_entry_excluded_terminal_boundary_included",
            "stress_funding": "discard_receipts_retain_payments",
            "daily_reentry": "force_four_fills_even_same_ranking",
            "edge_policy": "omit_partial_signal_days_or_uncovered_terminal_candles",
            "blocks": 5,
            "block_hours": 960,
            "block_warmup": "complete_prior_UTC_day_contained_in_each_block",
            "gate": "unchanged_batch_consistency_reasons_on_daily_pairs_plus_positive_1h_delay",
            "drawdown": "simultaneous_paired_bar_close_equity_not_worst_individual_sleeve",
            "limitations": "no_orderbooks_atomic_fills_exact_oracles_exchange_maintenance_or_pristine_holdout",
            **FLAGS,
        }
    )


def _write(output: Path, name: str, content: str) -> None:
    if len(content.encode()) > data.MAX_BYTES:
        raise ValueError("IBS artifact exceeds size limit")
    with (output / name).open("xb") as handle:
        handle.write(content.encode())


def run_ibs(data_root: Path, output: Path, *, replay: bool = False) -> dict[str, object]:
    """Declare one offline hypothesis before computing returns; replay never writes."""
    if type(replay) is not bool or not data_root.is_dir():
        raise ValueError("IBS requires a boolean replay mode and existing data directory")
    _regular_path(data_root)
    _regular_path(output)
    if replay and not output.is_dir():
        raise ValueError("IBS replay requires an existing output directory")
    if not replay and output.exists():
        raise ValueError("IBS output already exists; use exact replay or a new directory")
    hashes = _inputs(data_root)
    datasets, precisions, error = _prepare(data_root)
    declaration = _declaration(data_root, precisions, error)
    if hashes != _inputs(data_root):
        raise ValueError("IBS inputs changed during declaration")
    if replay:
        if _bytes(output / "declaration.json") != declaration.encode():
            raise ValueError("IBS replay declaration differs: inputs, code, sources or protocol changed")
    else:
        output.mkdir(parents=True, exist_ok=False)
        _write(output, "declaration.json", declaration)
    try:
        if error is not None:
            raise ValueError(error)
        result = evaluate_ibs(datasets, precisions)
    except ValueError as failure:
        result = {"status": "untestable", "reasons": [str(failure)], **FLAGS}
    result.update(classification=CLASSIFICATION, basket=COINS)
    summary: dict[str, object] = {
        "complete": result["status"] != "untestable",
        "status": result["status"],
        "reasons": result["reasons"],
        "request_attempts": 0,
        "intended_trials": 1,
        "result_file": "result.json",
        **FLAGS,
    }
    ledger = (
        "# Daily BTC/ETH/SOL IBS reversal\n\n"
        f"Status: {result['status']}. One fixed basket, no parameter search.\n\n"
        f"Reasons: {result['reasons']}\n\n"
        "Adaptive research on previously inspected history. No orders or exchange requests.\n"
        "Full metrics, paired trades and all five independent blocks are in result.json.\n"
        "Live eligibility and demonstrated future consistency remain false.\n"
    )
    artifacts = {"result.json": _encode(result), "summary.json": _encode(summary), "ledger.md": ledger}
    if _declaration(data_root, precisions, error) != declaration:
        raise ValueError("IBS code or inputs changed during evaluation")
    if replay and {path.name for path in output.iterdir()} != set(artifacts) | {"declaration.json"}:
        raise ValueError("IBS replay artifact set differs")
    for name, content in artifacts.items():
        if replay:
            if _bytes(output / name) != content.encode():
                raise ValueError(f"IBS replay artifact differs: {name}")
        else:
            _write(output, name, content)
    return summary
