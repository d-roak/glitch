"""Frozen, offline replications of published rules on already inspected history."""

from __future__ import annotations

import hashlib
import json
from dataclasses import asdict, dataclass
from decimal import Decimal
from pathlib import Path

from quant.batch import MARKETS, Block, consistency_reasons
from quant.data import HOUR_MS, MAX_BYTES, Dataset, load_dataset, validate_dataset
from quant.pair_experiment import _precision, _read
from quant.paper import simulate
from quant.published import HOURLY_CANDIDATES, SOURCES, aggregate_fifteen_minutes, signals_for
from quant.statistics import Statistics, trade_statistics

D = Decimal


@dataclass(frozen=True)
class TrialSpec:
    coin: str
    candidate: str
    dataset_file: str
    sz_decimals: int
    aggregate: bool = False


TRIALS = (
    *(TrialSpec(m.coin, candidate, m.dataset_file, m.sz_decimals) for m in MARKETS for candidate in HOURLY_CANDIDATES),
    TrialSpec("BTC", "btc_session_reversal", MARKETS[0].dataset_file, 5),
    TrialSpec("ETH", "eth_session_reversal", MARKETS[1].dataset_file, 4),
    *(
        TrialSpec(
            m.coin, "reversal_15m", f"reports/pairs-001/{m.coin.replace(':', '-')}-dataset.json", m.sz_decimals, True
        )
        for m in MARKETS
        if m.coin in {"BTC", "ETH", "SOL", "xyz:GOLD", "xyz:SILVER", "xyz:SP500", "xyz:XYZ100"}
    ),
)


@dataclass(frozen=True)
class Evaluation:
    coin: str
    candidate: str
    base: Statistics
    stress: Statistics
    delay: Statistics
    blocks: tuple[Block, ...]
    controls: dict[str, Statistics | None]
    control_errors: dict[str, str]
    reasons: tuple[str, ...]

    @property
    def passes(self) -> bool:
        return not self.reasons

    @property
    def status(self) -> str:
        if self.candidate == "reversal_15m":
            return "exploratory_only"
        return "historical_lead_only" if self.passes else "rejected"


def evaluate_trial(dataset: Dataset, candidate: str, *, sz_decimals: int) -> Evaluation:
    """Use the existing consistency gate plus positive one-bar-delayed net return."""
    validate_dataset(dataset)
    expected = "15m" if candidate == "reversal_15m" else "1h"
    if dataset.interval != expected or len(dataset.candles) < 1000:
        raise ValueError(f"Replication requires at least 1000 {expected} candles")
    if any(bar.volume == 0 or bar.trades == 0 for bar in dataset.candles):
        raise ValueError("Unobserved liquidity: zero-volume or zero-trade candle")
    signals = signals_for(dataset, candidate)
    rwa = ":" in dataset.coin

    def run(start: int, end: int, selected: tuple[float, ...], *, stress: bool = False) -> Statistics:
        bars = dataset.candles[start:end]
        events = tuple(event for event in dataset.funding if bars[0].start_ms <= event.time_ms < bars[-1].end_ms)
        result = simulate(
            bars,
            events,
            selected[start:end],
            sz_decimals=sz_decimals,
            fee_bps=D(27 if rwa else 9) if stress else D(9) if rwa else D("4.5"),
            slippage_bps=D(10 if stress else 2),
            credit_funding=not stress,
        )
        return trade_statistics(result, bars, events, credit_funding=not stress)

    count = len(dataset.candles)
    base = run(0, count, signals)
    stress = run(0, count, signals, stress=True)
    delay = run(0, count, (0.0,) + signals[:-1])
    # Funding validation requires UTC-hour boundaries, including for 15m bars.
    per_hour = HOUR_MS // (dataset.candles[0].end_ms - dataset.candles[0].start_ms)
    hours = count // per_hour
    bounds = tuple(hours * index // 5 * per_hour for index in range(6))
    blocks = tuple(
        Block(
            dataset.candles[start].start_ms,
            dataset.candles[end - 1].end_ms,
            run(start, end, signals),
            run(start, end, signals, stress=True),
        )
        for start, end in zip(bounds[:-1], bounds[1:], strict=True)
    )
    reasons = consistency_reasons(base, stress, blocks)
    if delay.return_pct <= 0:
        reasons += ("One-bar-delayed full-period net return is not positive",)
    controls: dict[str, Statistics | None] = {}
    control_errors: dict[str, str] = {}
    for name, signal in (("flat", 0.0), ("long", 1.0), ("short", -1.0)):
        try:
            controls[name] = run(0, count, (signal,) * count)
        except ValueError as error:
            # Baseline failure must not erase the candidate's completed evidence.
            controls[name] = None
            control_errors[name] = str(error)
    return Evaluation(dataset.coin, candidate, base, stress, delay, blocks, controls, control_errors, reasons)


def _encode(value: object) -> str:
    return json.dumps(value, default=str, sort_keys=True, indent=2, allow_nan=False) + "\n"


def _sha(path: Path) -> str:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Replication inputs must be regular files, not symlinks")
    with path.open("rb") as handle:
        raw = handle.read(MAX_BYTES + 1)
    if len(raw) > MAX_BYTES:
        raise ValueError("Replication input exceeds the 16 MiB limit")
    return hashlib.sha256(raw).hexdigest()


def _declaration(data_root: Path) -> dict[str, object]:
    files = sorted(
        {trial.dataset_file for trial in TRIALS}
        | {"reports/pairs-001/native-metadata.json", "reports/pairs-001/xyz-metadata.json"}
    )
    if any((data_root / name).is_symlink() for name in files):
        raise ValueError("Replication inputs must be regular files, not symlinks")
    sources = {candidate: SOURCES[candidate] for candidate in sorted({trial.candidate for trial in TRIALS})}
    return {
        "schema_version": 3,
        "classification": "exploratory_reused_history",
        "exploratory_only_candidates": ["reversal_15m"],
        "trials": [asdict(trial) for trial in TRIALS],
        "inputs": {name: _sha(data_root / name) if (data_root / name).is_file() else None for name in files},
        "sources": sources,
        "source_declaration_sha256": hashlib.sha256(_encode(sources).encode()).hexdigest(),
        "parameters": {
            "connors_r2_hourly": {
                "rsi": "Wilder2",
                "trend": "close>SMA200",
                "entry": "RSI[t-2]<65_and_RSI[t]<RSI[t-1]<RSI[t-2]",
                "exit": "RSI>75",
                "direction": "long_only",
                "adaptation": "daily_equity_rule_on_hourly_perps",
            },
            "alvarez_rsi5_hourly": {
                "rsi": "Wilder5",
                "trend": "close>SMA200",
                "entry": "RSI<20",
                "exit": "RSI>65",
                "direction": "long_only",
                "adaptation": "daily_equity_rule_on_hourly_perps",
            },
            "bollinger_squeeze_hourly": {
                "bands": "SMA20_plus_minus_2_population_std",
                "squeeze": "125_bar_minimum_relative_bandwidth",
                "entry": "close_outside_band_after_squeeze_in_prior5_bars",
                "exit": "cross_middle_band",
                "direction": "long_short",
                "adaptation": "fixed_hourly_interpretation_of_published_squeeze",
            },
            "btc_session_reversal": {
                "day_utc": [8, 20],
                "night_utc": [20, 8],
                "direction": "negative_sign_prior_same_session_return",
                "lag_hours": 24,
            },
            "eth_session_reversal": {
                "day_utc": [5, 17],
                "night_utc": [17, 5],
                "day_direction": "negative_sign_prior_same_session_return",
                "night_direction": "long",
                "lag_hours": 24,
            },
            "reversal_15m": {"direction": "negative_sign_previous_complete_bar_close_minus_open", "zero": "flat"},
        },
        "session_sizing_adaptation": "same_target_keeps_fixed_quantity_no_per_session_reinvestment",
        "code_sha256": {
            name: _sha(Path(__file__).with_name(name))
            for name in (
                "replication.py",
                "published.py",
                "paper.py",
                "statistics.py",
                "batch.py",
                "data.py",
                "pair_experiment.py",
            )
        },
        "initial_usdc": "100",
        "entry_exposure_fraction": "0.25",
        "minimum_notional_usdc": "10",
        "base_fees_bps_native_rwa": ["4.5", "9"],
        "base_slippage_bps": "2",
        "stress_fees_bps_native_rwa": ["9", "27"],
        "stress_slippage_bps": "10",
        "stress_funding_receipts": False,
        "funding_price": "containing_candle_open_proxy_not_historical_oracle",
        "terminal_policy": "last_covered_open_after_boundary_funding_no_new_entry",
        "blocks": 5,
        "block_policy": "five_near_equal_contiguous_UTC_hour_aligned_blocks_reset_capital_each_block",
        "gate": "existing_batch_consistency_reasons_and_positive_extra_one_bar_delay_return",
        "controls": ["flat", "long", "short"],
        "control_failure_policy": "null_statistics_and_explicit_error_preserve_candidate_results",
        "execution": "next_open_taker_no_maker_fill_assumptions",
        "live_eligible": False,
    }


def _filename(spec: TrialSpec) -> str:
    return f"{spec.coin.replace(':', '-')}-{spec.candidate}.json"


def _evaluate(data_root: Path) -> tuple[dict[str, str], dict[str, object]]:
    artifacts: dict[str, str] = {}
    rows: list[dict[str, object]] = []
    ledger = [
        "# Published strategy replication ledger",
        "",
        "Exploratory reused history; all intended trials remain in the denominator. No live eligibility.",
        "Every trial uses a separate simulated 100 USDC account, not a combined deployable portfolio.",
        "Fees, slippage and candle-open proxy funding are included. Exact oracle funding is unavailable.",
        "A historical lead still requires untouched prospective data and execution validation.",
        "",
        "| Market | Candidate | Base % | Stress % | Delay % | Trades | Status |",
        "| --- | --- | ---: | ---: | ---: | ---: | --- |",
    ]
    remarks: list[str] = []
    completed = 0
    leads: list[dict[str, str]] = []
    for spec in TRIALS:
        path = data_root / spec.dataset_file
        report: dict[str, object] = {"coin": spec.coin, "candidate": spec.candidate, "live_eligible": False}
        if not path.is_file():
            reason_text = "Declared dataset unavailable; no network fallback"
            report.update(status="unavailable", reasons=[reason_text])
        else:
            try:
                dataset = load_dataset(path)
                if dataset.coin != spec.coin or dataset.network != "mainnet":
                    raise ValueError("Dataset market/network differs from declared input")
                if spec.aggregate:
                    if any(bar.volume == 0 or bar.trades == 0 for bar in dataset.candles):
                        raise ValueError("Unobserved liquidity in source five-minute candles")
                    dex = "xyz" if ":" in spec.coin else "native"
                    metadata = data_root / f"reports/pairs-001/{dex}-metadata.json"
                    if not metadata.is_file():
                        raise ValueError("Cached active USDC market metadata unavailable")
                    precision = _precision(_read(metadata), dex)
                    if precision.get(spec.coin) != spec.sz_decimals:
                        raise ValueError("Cached active USDC market precision differs from declared input")
                    dataset = aggregate_fifteen_minutes(dataset)
                evaluation = evaluate_trial(dataset, spec.candidate, sz_decimals=spec.sz_decimals)
            except ValueError as error:
                # A failed model assumption is evidence, not permission to omit a trial.
                reason_text = str(error)
                report.update(status="untestable", reasons=[reason_text])
            else:
                completed += 1
                status = evaluation.status
                report.update(asdict(evaluation), status=status, passes=evaluation.passes)
                reason_text = "; ".join(evaluation.reasons) or "Numerical screen passed"
                if status == "exploratory_only":
                    reason_text += "; 15-minute baseline is exploratory regardless of the screen"
                if status == "historical_lead_only":
                    leads.append({"coin": spec.coin, "candidate": spec.candidate})
                ledger.append(
                    f"| {spec.coin} | {spec.candidate} | {evaluation.base.return_pct:.3f} "
                    f"| {evaluation.stress.return_pct:.3f} | {evaluation.delay.return_pct:.3f} "
                    f"| {evaluation.base.trades} | {status} |"
                )
                blocks = ", ".join(f"{b.base.return_pct:.3f}%/{b.stress.return_pct:.3f}%" for b in evaluation.blocks)
                remarks.append(f"- {spec.coin} / {spec.candidate}: base/stress blocks {blocks}.")
        if report["status"] in ("unavailable", "untestable"):
            ledger.append(f"| {spec.coin} | {spec.candidate} | n/a | n/a | n/a | n/a | {report['status']} |")
        remarks.append(f"- {spec.coin} / {spec.candidate}: {reason_text}.")
        artifacts[_filename(spec)] = _encode(report)
        rows.append({"coin": spec.coin, "candidate": spec.candidate, "status": report["status"]})

    breadth: dict[str, object] = {}
    breadth_table = [
        "## Cross-market breadth",
        "",
        "| Candidate | Markets intended | Markets completed | Historical lead markets | Classification |",
        "| --- | ---: | ---: | --- | --- |",
    ]
    for candidate in sorted({spec.candidate for spec in TRIALS}):
        candidate_rows = [row for row in rows if row["candidate"] == candidate]
        completed_markets = sum(row["status"] not in ("untestable", "unavailable") for row in candidate_rows)
        lead_markets = [lead["coin"] for lead in leads if lead["candidate"] == candidate]
        classification = ("no_historical_leads", "single_asset_lead", "multi_asset_leads")[min(len(lead_markets), 2)]
        if candidate == "reversal_15m":
            classification = "exploratory_only"
        breadth[candidate] = {
            "intended_markets": len(candidate_rows),
            "completed_markets": completed_markets,
            "historical_lead_markets": lead_markets,
            "classification": classification,
        }
        breadth_table.append(
            f"| {candidate} | {len(candidate_rows)} | {completed_markets} | "
            f"{', '.join(lead_markets) or 'None'} | {classification} |"
        )
    summary: dict[str, object] = {
        "classification": "exploratory_reused_history",
        "intended_trials": len(TRIALS),
        "completed_trials": completed,
        "historical_leads": leads,
        "breadth": breadth,
        "trials": rows,
        "live_eligible": False,
    }
    artifacts["summary.json"] = _encode(summary)
    artifacts["ledger.md"] = "\n".join(ledger + [""] + breadth_table + ["", "## Remarks", ""] + remarks) + "\n"
    return artifacts, summary


def run_replication(data_root: Path, output: Path, *, replay: bool = False) -> dict[str, object]:
    """Declare before evaluation; replay validates every byte without writes or network."""
    if not data_root.is_dir():
        raise ValueError("Replication data root must be an existing directory")
    declaration = _encode(_declaration(data_root))
    if replay:
        if not output.is_dir() or output.is_symlink():
            raise ValueError("Replay requires an existing non-symlink output directory")
        saved = output / "declaration.json"
        if not saved.is_file() or saved.is_symlink() or saved.read_text() != declaration:
            raise ValueError("Replay declaration differs: input, source, code or protocol changed")
    else:
        output.mkdir(parents=True, exist_ok=False)
        with (output / "declaration.json").open("x", encoding="utf-8") as handle:
            handle.write(declaration)
    artifacts, summary = _evaluate(data_root)
    if _encode(_declaration(data_root)) != declaration:
        raise ValueError("Input, source, code or protocol changed during evaluation")
    if replay:
        expected = set(artifacts) | {"declaration.json"}
        if {path.name for path in output.iterdir()} != expected:
            raise ValueError("Replay artifact set differs from declaration")
        for name, text in artifacts.items():
            path = output / name
            if not path.is_file() or path.is_symlink() or path.read_text() != text:
                raise ValueError(f"Replay artifact differs from recomputed result: {name}")
    else:
        for name, text in artifacts.items():
            with (output / name).open("x", encoding="utf-8") as handle:
                handle.write(text)
    return summary
