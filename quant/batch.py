"""Declared exploratory comparisons on existing history; never a live promotion."""

from __future__ import annotations

import hashlib
import json
from collections.abc import Callable, Sequence
from dataclasses import asdict, dataclass
from decimal import Decimal
from pathlib import Path

from quant.candidates import ALL_CANDIDATES, signals_for
from quant.data import Candle, Dataset, Funding, load_dataset, validate_dataset
from quant.paper import simulate
from quant.statistics import Statistics, trade_statistics

D = Decimal


@dataclass(frozen=True)
class Market:
    coin: str
    asset_class: str
    dataset_file: str
    sz_decimals: int


MARKETS = (
    Market("BTC", "crypto", "datasets/btc-initial-4800h.json", 5),
    Market("ETH", "crypto", "datasets/eth-initial-4800h.json", 4),
    Market("SOL", "crypto", "datasets/sol-initial-4800h.json", 2),
    *(
        Market(f"xyz:{coin}", group, f"reports/rwa-initial/xyz-{coin}-dataset.json", precision)
        for coin, group, precision in (
            ("GOLD", "commodity", 4),
            ("SILVER", "commodity", 2),
            ("CL", "commodity", 3),
            ("COPPER", "commodity", 2),
            ("SP500", "index", 3),
            ("XYZ100", "index", 4),
            ("NVDA", "stock", 3),
            ("TSLA", "stock", 3),
        )
    ),
)


@dataclass(frozen=True)
class Block:
    start_ms: int
    end_ms: int
    base: Statistics
    stress: Statistics


@dataclass(frozen=True)
class Trial:
    coin: str
    candidate: str
    base: Statistics
    stress: Statistics
    blocks: tuple[Block, ...]
    reasons: tuple[str, ...]

    @property
    def passes(self) -> bool:
        return not self.reasons


def evaluate_trial(
    dataset: Dataset,
    candidate: str,
    *,
    sz_decimals: int,
    signal: Callable[[tuple[Candle, ...], tuple[Funding, ...], str], Sequence[float]] = signals_for,
) -> Trial:
    validate_dataset(dataset)
    if dataset.interval != "1h" or len(dataset.candles) < 1000:
        raise ValueError("Batch requires at least 1000 contiguous hourly candles")
    if any(bar.volume == 0 or bar.trades == 0 for bar in dataset.candles):
        raise ValueError("Unobserved liquidity: zero-volume or zero-trade candle")
    signals = signal(dataset.candles, dataset.funding, candidate)
    rwa = ":" in dataset.coin

    def run(start: int, end: int, *, stress: bool) -> Statistics:
        bars = dataset.candles[start:end]
        events = tuple(event for event in dataset.funding if bars[0].start_ms <= event.time_ms < bars[-1].end_ms)
        result = simulate(
            bars,
            events,
            signals[start:end],
            sz_decimals=sz_decimals,
            fee_bps=D(27 if rwa else 9) if stress else D(9) if rwa else D("4.5"),
            slippage_bps=D(10 if stress else 2),
            credit_funding=not stress,
        )
        return trade_statistics(result, bars, events, credit_funding=not stress)

    count = len(dataset.candles)
    base, stress = run(0, count, stress=False), run(0, count, stress=True)
    blocks = tuple(
        Block(
            dataset.candles[count * i // 5].start_ms,
            dataset.candles[count * (i + 1) // 5 - 1].end_ms,
            run(count * i // 5, count * (i + 1) // 5, stress=False),
            run(count * i // 5, count * (i + 1) // 5, stress=True),
        )
        for i in range(5)
    )
    return Trial(dataset.coin, candidate, base, stress, blocks, consistency_reasons(base, stress, blocks))


def consistency_reasons(base: Statistics, stress: Statistics, blocks: tuple[Block, ...]) -> tuple[str, ...]:
    if len(blocks) != 5:
        raise ValueError("Expected exactly five chronological blocks")
    reasons: list[str] = []
    if sum(block.base.return_pct > 0 for block in blocks) < 4:
        reasons.append("Fewer than 4/5 positive base blocks")
    if sum(block.stress.return_pct > 0 for block in blocks) < 4:
        reasons.append("Fewer than 4/5 positive stress blocks")
    if base.return_pct <= 0 or stress.return_pct <= 0:
        reasons.append("Full-period return not positive in both cost cases")
    if min(base.drawdown_pct, stress.drawdown_pct) < -5:
        reasons.append("Base or stressed bar-close drawdown exceeds 5%")
    if base.trades < 30:
        reasons.append("Fewer than 30 full-period closed positions")
    if base.profit_factor is None or base.profit_factor < D("1.2"):
        reasons.append("Net profit factor below 1.2 or undefined")
    return tuple(reasons)


def cross_market_pass(passing_coins: set[str]) -> bool:
    intended = {market.coin for market in MARKETS}
    if not passing_coins <= intended:
        raise ValueError("Unknown market in cross-market results")
    classes = {market.asset_class for market in MARKETS if market.coin in passing_coins}
    return len(passing_coins) * 100 >= 60 * len(MARKETS) and len(classes) >= 2


def run_batch(data_root: Path, output: Path) -> dict[str, object]:
    """Write declaration and hashes before evaluating any candidate; refuse overwrite."""
    output.mkdir(parents=True, exist_ok=False)
    inputs: list[dict[str, object]] = []
    for market in MARKETS:
        path = data_root / market.dataset_file
        inputs.append(
            {**asdict(market), "sha256": hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else None}
        )
    declaration = {
        "schema_version": 2,
        "terminal_policy": "last_covered_open_after_boundary_funding_no_new_entry",
        "classification": "exploratory_reused_history",
        "candidates": list(ALL_CANDIDATES),
        "inputs": inputs,
        "initial_usdc_per_market": "100",
        "entry_exposure_fraction": "0.25",
        "blocks": 5,
        "base_fees_bps_native_rwa": ["4.5", "9"],
        "base_slippage_bps": "2",
        "stress_fees_bps_native_rwa": ["9", "27"],
        "stress_slippage_bps": "10",
        "stress_funding_receipts": False,
        "market_gate": (
            "4/5 positive blocks in each case; both full returns positive; both drawdowns >= -5%; >=30 trades; PF>=1.2"
        ),
        "cross_market_gate": "At least 60% of 11 intended markets and at least 2 asset classes",
        "code_sha256": {
            name: hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest()
            for name in (
                "batch.py",
                "candidates.py",
                "paper.py",
                "statistics.py",
                "experiment.py",
                "strategy.py",
                "data.py",
            )
        },
        "live_eligible": False,
    }

    def write(name: str, value: object) -> None:
        with (output / name).open("x", encoding="utf-8") as handle:
            handle.write(json.dumps(value, default=str, indent=2, allow_nan=False) + "\n")

    write("declaration.json", declaration)
    trials: list[Trial] = []
    unavailable: list[dict[str, str]] = []
    common_window: tuple[int, int] | None = None
    for market, provenance in zip(MARKETS, inputs, strict=True):
        path = data_root / market.dataset_file
        if not path.is_file():
            unavailable.append(
                {"coin": market.coin, "reason": "Declared dataset unavailable; no shortened-window substitute"}
            )
            continue
        if hashlib.sha256(path.read_bytes()).hexdigest() != provenance["sha256"]:
            raise ValueError("Dataset changed after declaration")
        dataset = load_dataset(path)
        if dataset.coin != market.coin or dataset.network != "mainnet":
            raise ValueError("Dataset market/network differs from declared input")
        window = (dataset.start_ms, dataset.end_ms)
        if common_window is not None and window != common_window:
            raise ValueError("All datasets must cover the same declared window")
        common_window = window
        for candidate in ALL_CANDIDATES:
            trial = evaluate_trial(dataset, candidate, sz_decimals=market.sz_decimals)
            trials.append(trial)
            write(f"{market.coin.replace(':', '-')}-{candidate}.json", {**asdict(trial), "passes": trial.passes})
        print(f"Evaluated {market.coin}: {len(ALL_CANDIDATES)} candidates", flush=True)
    strategies: list[dict[str, object]] = []
    for candidate in ALL_CANDIDATES:
        matching = [trial for trial in trials if trial.candidate == candidate]
        passing = {trial.coin for trial in matching if trial.passes}
        strategies.append(
            {
                "candidate": candidate,
                "tested_markets": len(matching),
                "intended_markets": len(MARKETS),
                "positive_base_markets": sum(trial.base.return_pct > 0 for trial in matching),
                "positive_stress_markets": sum(trial.stress.return_pct > 0 for trial in matching),
                "consistent_markets": sorted(passing),
                "cross_market_pass": cross_market_pass(passing),
            }
        )
    summary: dict[str, object] = {
        "classification": "exploratory_reused_history",
        "strategies": strategies,
        "unavailable": unavailable,
        "completed_trials": len(trials),
        "live_eligible": False,
    }
    write("summary.json", summary)
    with (output / "ledger.md").open("x", encoding="utf-8") as handle:
        handle.write(render_ledger(trials, unavailable))
    return summary


def render_ledger(trials: list[Trial], unavailable: list[dict[str, str]]) -> str:
    def number(value: Decimal | None) -> str:
        return "n/a" if value is None else f"{value:.2f}"

    lines = [
        "# Strategy trial ledger",
        "",
        "Exploratory reused history. No live eligibility. Each market starts with a separate simulated 100 USDC.",
        "",
        "Returns and drawdowns are percentages. Win rates use net round-trip P&L "
        "after fees, slippage and modeled funding.",
        "The Wilson lower bound is descriptive and assumes independent trades; "
        "serial dependence and multiple testing invalidate a confidence claim.",
        "Profit factor is undefined without losses. A high win rate cannot override a negative expectancy.",
        "",
    ]
    for candidate in ALL_CANDIDATES:
        lines += [
            f"## {candidate}",
            "",
            "| Market | Net % | Stress % | DD % | Stress DD % | Trades | Win % | Win lower % "
            "| PF | Base blocks | Stress blocks | Pass |",
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |",
        ]
        matching = [trial for trial in trials if trial.candidate == candidate]
        for trial in matching:
            base, stress = trial.base, trial.stress
            lines.append(
                f"| {trial.coin} | {number(base.return_pct)} | {number(stress.return_pct)} "
                f"| {number(base.drawdown_pct)} | {number(stress.drawdown_pct)} | {base.trades} "
                f"| {number(base.win_rate_pct)} | {number(base.win_rate_lower_95_pct)} "
                f"| {number(base.profit_factor)} | {sum(b.base.return_pct > 0 for b in trial.blocks)}/5 "
                f"| {sum(b.stress.return_pct > 0 for b in trial.blocks)}/5 | {'yes' if trial.passes else 'no'} |"
            )
        lines += ["", "### Trade risks and remarks", ""]
        for trial in matching:
            stats = trial.base
            expectancy = sum(stats.net_trade_pnls, D(0)) / stats.trades if stats.trades else None
            remarks = (
                "; ".join(trial.reasons)
                if trial.reasons
                else "Passed this historical screen; prospective evidence is still required"
            )
            lines.append(
                f"- {trial.coin}: average win {number(stats.average_win_usdc)} USDC; "
                f"average loss {number(stats.average_loss_usdc)} USDC; expectancy {number(expectancy)} USDC/trade; "
                f"worst trade {number(stats.worst_trade_usdc)} USDC; "
                f"longest losing streak {stats.max_losing_streak}. {remarks}."
            )
            blocks = ", ".join(
                f"{number(block.base.return_pct)}%/{number(block.stress.return_pct)}% ({block.base.trades} trades)"
                for block in trial.blocks
            )
            lines.append(f"  Chronological blocks, base/stress: {blocks}.")
        lines.append("")
    lines += ["## Unavailable markets", ""]
    lines.extend(f"- {item['coin']}: {item['reason']}." for item in unavailable)
    return "\n".join(lines) + "\n"
