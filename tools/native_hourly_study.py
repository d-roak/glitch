"""Run the fixed native hourly study on local cached Hyperliquid datasets."""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import time
from bisect import bisect_left
from collections.abc import Set
from dataclasses import asdict, dataclass
from decimal import Decimal
from pathlib import Path
from typing import Any

import pyarrow as pa
from glitch import _native
from glitch.engine import replay_hourly
from glitch.techniques import TECHNIQUES, Batch

from quant.batch import MARKETS, Block, Market, Trial, evaluate_trial
from quant.data import MAX_BYTES, Dataset
from quant.lab_batch import UNAVAILABLE, _code_digest, _dataset, _encode
from quant.technique import check_batch_causality

THRESHOLDS = (
    "4 of 5 positive blocks per cost case, positive full returns, max 5% drawdown, "
    "30 base trades, base profit factor 1.2"
)
CASES = ("base", "stress")


@dataclass(frozen=True)
class Candle:
    end_ms: int
    high: Decimal
    low: Decimal
    close: Decimal


@dataclass(frozen=True)
class Funding:
    time_ms: int
    rate: Decimal


@dataclass(frozen=True)
class ArrowHistory:
    bars: pa.RecordBatch
    funding: pa.RecordBatch

    @classmethod
    def from_dataset(cls, dataset: Dataset, *, perturb: bool = False) -> ArrowHistory:
        def decimals(values: list[Decimal]) -> pa.Array:
            # Decimal text preserves the exact value without imposing an Arrow scale.
            return pa.array([format(value, "f") for value in values], type=pa.string())

        candles = dataset.candles
        bars = pa.record_batch(
            [
                pa.array([bar.start_ms for bar in candles], type=pa.uint64()),
                pa.array([bar.end_ms for bar in candles], type=pa.uint64()),
                *(
                    decimals([getattr(bar, field) * 2 if perturb else getattr(bar, field) for bar in candles])
                    for field in ("open", "high", "low", "close")
                ),
            ],
            names=["start_ms", "end_ms", "open", "high", "low", "close"],
        )
        events = pa.record_batch(
            [
                pa.array([event.time_ms for event in dataset.funding], type=pa.uint64()),
                decimals([event.rate.copy_negate() if perturb else event.rate for event in dataset.funding]),
            ],
            names=["time_ms", "rate"],
        )
        return cls(bars, events)

    def inputs(self) -> Batch:
        return Batch(
            tuple(
                Candle(row["end_ms"], Decimal(row["high"]), Decimal(row["low"]), Decimal(row["close"]))
                for row in self.bars.to_pylist()
            ),
            tuple(Funding(row["time_ms"], Decimal(row["rate"])) for row in self.funding.to_pylist()),
        )


def _plan(path: Path) -> tuple[str, str]:
    frozen, digest = _native.freeze_study(path.read_text(encoding="utf-8"))
    expected = {
        "version": 1,
        "id": "hourly-native-replay",
        "declared_trials": len(MARKETS) * len(TECHNIQUES),
        "inherited_trials": None,
        "splitter": "five contiguous chronological blocks; reset capital per block",
        "cost_cases": list(CASES),
        "delays": ["next open"],
        "controls": ["legacy batch comparison", "sampled prefix and future perturbation"],
        "thresholds": {"market": THRESHOLDS},
        "grid": {"market": [market.coin for market in MARKETS], "candidate": list(TECHNIQUES)},
        "supplemental": [],
        "layers": {},
    }
    if json.loads(frozen) != expected:
        raise ValueError("Study declaration differs from the fixed native hourly plan")
    return frozen, digest


def _evaluate(dataset: Dataset, history: ArrowHistory, market: Market, candidate: str, seed: str) -> dict[str, Any]:
    # The frozen path independently validates inputs and provides the comparison baseline.
    legacy = evaluate_trial(dataset, candidate, sz_decimals=market.sz_decimals)
    batch = history.inputs()
    future = ArrowHistory.from_dataset(dataset, perturb=True).inputs()
    funding_times = [event.time_ms for event in batch.funding]

    def cutoff(stop: int) -> int:
        return bisect_left(funding_times, batch.candles[stop - 1].end_ms)

    technique = TECHNIQUES[candidate]
    signals = technique.signal(batch, None)
    if signals.typecode != "b" or len(signals) != len(batch.candles) or set(signals) - {-1, 0, 1}:
        raise ValueError("Expected one signed-byte direction per bar in {-1, 0, 1}")
    causal = check_batch_causality(
        batch,
        size=len(batch.candles),
        run=lambda inputs: technique.signal(inputs, None),
        prefix=lambda stop: Batch(batch.candles[:stop], batch.funding[: cutoff(stop)]),
        alter_future=lambda stop: Batch(
            (*batch.candles[:stop], *future.candles[stop:]),
            (*batch.funding[: cutoff(stop)], *future.funding[cutoff(stop) :]),
        ),
        seed=int(seed, 16),
    )
    bars = [(row["start_ms"], row["open"], row["high"], row["low"], row["close"]) for row in history.bars.to_pylist()]
    funding = [(row["time_ms"], row["rate"]) for row in history.funding.to_pylist()]
    rwa = ":" in market.coin

    def period(start: int, stop: int, old: Block | Trial) -> dict[str, Any]:
        start_ms, end_ms = bars[start][0], batch.candles[stop - 1].end_ms
        events = funding[bisect_left(funding_times, start_ms) : bisect_left(funding_times, end_ms)]
        metrics: dict[str, Any] = {"start_ms": start_ms, "end_ms": end_ms, "legacy": {}}
        for case, fee, slippage, credit in (
            ("base", "9" if rwa else "4.5", "2", True),
            ("stress", "27" if rwa else "9", "10", False),
        ):
            replay = json.loads(
                replay_hourly(
                    bars[start:stop],
                    events,
                    list(signals[start:stop]),
                    initial_cash="100",
                    exposure="0.25",
                    min_notional="10",
                    size_decimals=market.sz_decimals,
                    fee_bps=fee,
                    slippage_bps=slippage,
                    credit_funding=credit,
                    statistics=True,
                )
            )
            stats = replay["statistics"]
            previous = getattr(old, case)
            stats["return_delta_pct_points"] = str(Decimal(stats["return_pct"]) - previous.return_pct)
            metrics[case] = stats
            metrics["legacy"][case] = asdict(previous)
        return metrics

    count = len(bars)
    full = period(0, count, legacy)
    blocks = [period(count * i // 5, count * (i + 1) // 5, old) for i, old in enumerate(legacy.blocks)]
    reasons = _consistency(full, blocks)
    return {
        "engine_id": "hourly-paper-v1",
        "live_eligible": False,
        "full": full,
        "blocks": blocks,
        "passes": not reasons and causal.failure is None,
        "reasons": reasons,
        "legacy_reasons": legacy.reasons,
        "causality": asdict(causal),
    }


def _consistency(full: dict[str, Any], blocks: list[dict[str, Any]]) -> list[str]:
    reasons = [
        f"Fewer than 4/5 positive {case} blocks"
        for case in CASES
        if sum(Decimal(block[case]["return_pct"]) > 0 for block in blocks) < 4
    ]
    if any(Decimal(full[case]["return_pct"]) <= 0 for case in CASES):
        reasons.append("Full-period return is not positive in both cost cases")
    if any(Decimal(full[case]["drawdown_pct"]) < -5 for case in CASES):
        reasons.append("Base or stressed bar-close drawdown exceeds 5%")
    if full["base"]["trades"] < 30:
        reasons.append("Fewer than 30 full-period closed positions")
    factor = full["base"]["profit_factor"]
    if factor is None or Decimal(factor) < Decimal("1.2"):
        reasons.append("Net profit factor below 1.2 or undefined")
    return reasons


def run(plan: Path, cache: Path, output: Path) -> str:
    frozen, digest = _plan(plan)
    declared_at_ms = time.time_ns() // 1_000_000
    evaluator = hashlib.sha256(
        Path(__file__).read_bytes() + _code_digest().encode() + pa.__version__.encode()
    ).hexdigest()
    output.mkdir(parents=True, exist_ok=False)
    (output / "declaration.json").write_text(frozen + "\n", encoding="utf-8")
    (output / "provenance").mkdir()

    cells = []
    inputs: dict[str, tuple[Market, str]] = {}
    files: dict[str, tuple[str, str]] = {}
    histories: dict[str, tuple[str, Dataset, ArrowHistory]] = {}
    window = None
    for market in MARKETS:
        market_id = market.coin.replace(":", "-")
        source = cache / market.dataset_file
        record: dict[str, object] = {
            "id": market_id,
            "content_sha256": "0" * 64,
            "provenance_sha256": "0" * 64,
            "coverage_start_ms": 0,
            "coverage_end_ms": 1,
        }
        try:
            with source.open("rb") as handle:
                content = handle.read(MAX_BYTES + 1)
        except FileNotFoundError:
            pass  # The runner records absent cache cells as unavailable.
        else:
            dataset = _dataset(content, market, output)
            coverage = (dataset.start_ms, dataset.end_ms)
            if window is not None and coverage != window:
                raise ValueError("All datasets must cover the same declared window")
            window = coverage
            content_digest = hashlib.sha256(content).hexdigest()
            provenance = output / "provenance" / f"{market_id}.json"
            provenance.write_text(
                _encode(
                    {
                        "market": market.coin,
                        "dataset_file": market.dataset_file,
                        "sha256": content_digest,
                        "coverage_ms": coverage,
                    }
                ),
                encoding="utf-8",
            )
            record.update(
                content_sha256=content_digest,
                provenance_sha256=hashlib.sha256(provenance.read_bytes()).hexdigest(),
                coverage_start_ms=coverage[0],
                coverage_end_ms=coverage[1],
            )
            histories[market.coin] = (content_digest, dataset, ArrowHistory.from_dataset(dataset))
            files[market_id] = (str(source), str(provenance))

        for candidate in TECHNIQUES:
            cell = f"{market_id}-{candidate}"
            inputs[cell] = (market, candidate)
            cells.append(
                {
                    "id": cell,
                    "dataset": record,
                    "config": {"plan_sha256": digest, "technique": candidate, "sz_decimals": market.sz_decimals},
                }
            )

    def evaluate(cell: str, content: bytes, seed: str) -> str:
        market, candidate = inputs[cell]
        expected, dataset, history = histories[market.coin]
        if hashlib.sha256(content).hexdigest() != expected:
            raise ValueError("Verified dataset differs from the Arrow snapshot")
        return _encode(_evaluate(dataset, history, market, candidate, seed))

    events = _native.run_offline_study(
        str(output / "study.sqlite3"), _encode(cells), files, evaluator, declared_at_ms, evaluate
    )
    return _report(events, inputs, histories.keys(), output)


def _report(events: list[str], inputs: dict[str, tuple[Market, str]], available: Set[str], output: Path) -> str:
    counts = dict(completed=0, unavailable=0, failed=0)
    rows = []
    for raw in events:
        event = json.loads(raw)
        cell = event["cell_id"]
        market, candidate = inputs[cell]
        outcome = event["outcome"]
        label = f"{market.coin} / {candidate}"
        if outcome["status"] != "completed":
            unavailable = outcome["status"] == "unavailable" and market.coin not in available
            counts["unavailable" if unavailable else "failed"] += 1
            rows.append({"id": label, "n": 0, "score": None, "note": UNAVAILABLE if unavailable else outcome["reason"]})
            continue
        result = outcome["metrics"]
        (output / f"{cell}.json").write_text(_encode(result), encoding="utf-8")
        base = result["full"]["base"]
        failure = result["causality"]["failure"]
        counts["completed" if failure is None else "failed"] += 1
        note = "; ".join(result["reasons"]) or "Native market gate passed"
        if failure is not None:
            note = f"Causality check failed: {failure}"
        rows.append(
            {
                "id": label,
                "n": base["trades"],
                "score": base["return_pct"] if base["trades"] else None,
                "note": f"{note}. Base return delta vs legacy: {base['return_delta_pct_points']} pp.",
            }
        )

    (output / "comparison.json").write_text(
        _encode(
            {
                "study": "Native hourly replay vs legacy batch",
                "metric": "Native base net return (%)",
                "sample_unit": "closed positions",
                "rows": rows,
            }
        ),
        encoding="utf-8",
    )
    summary = _encode({**counts, "classification": "exploratory_reused_history", "live_eligible": False})
    (output / "summary.json").write_text(summary, encoding="utf-8")
    if counts["failed"] or not counts["completed"]:
        raise ValueError(f"No usable study or failed cells; see {output / 'comparison.json'}")
    return summary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        summary = run(args.plan, args.cache, args.output)
    except (ValueError, OSError) as error:
        print(f"native-hourly-study: {error}", file=sys.stderr)
        return 2
    sys.stdout.write(summary)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
