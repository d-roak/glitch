"""Offline worked example comparing registered signals with the fixed legacy batch."""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import time
from bisect import bisect_left
from dataclasses import asdict, replace
from decimal import Decimal
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from glitch import _native, techniques
from glitch.techniques import TECHNIQUES, Batch

from quant.batch import MARKETS, Block, Market, Trial, consistency_reasons, evaluate_trial
from quant.data import MAX_BYTES, Dataset, load_dataset
from quant.paper import simulate
from quant.statistics import Statistics, trade_statistics
from quant.technique import CausalityReport, check_batch_causality

UNAVAILABLE = "Declared dataset unavailable; no shortened-window substitute"


def _encode(value: object) -> str:
    return json.dumps(value, default=str, indent=2, allow_nan=False) + "\n"


def _trial_bytes(trial: Trial) -> str:
    return _encode({**asdict(trial), "passes": trial.passes})


def _causality(dataset: Dataset, candidate: str, seed: int) -> CausalityReport:
    candles, funding = dataset.candles, dataset.funding

    def cutoff(stop: int) -> int:
        return bisect_left(funding, candles[stop - 1].end_ms, key=lambda event: event.time_ms)

    def alter_future(stop: int) -> Batch:
        boundary = cutoff(stop)
        return Batch(
            candles[:stop]
            + tuple(
                replace(bar, open=bar.open * 2, high=bar.high * 2, low=bar.low * 2, close=bar.close * 2)
                for bar in candles[stop:]
            ),
            funding[:boundary] + tuple(replace(event, rate=-event.rate) for event in funding[boundary:]),
        )

    return check_batch_causality(
        Batch(candles, funding),
        size=len(candles),
        run=lambda batch: TECHNIQUES[candidate].signal(batch, None),
        prefix=lambda stop: Batch(candles[:stop], funding[: cutoff(stop)]),
        alter_future=alter_future,
        seed=seed,
    )


def _evaluate_registered(dataset: Dataset, market: Market, candidate: str) -> Trial:
    # Freeze this candidate-independent wiring against the legacy batch artifacts.
    if dataset.interval != "1h" or len(dataset.candles) < 1000:
        raise ValueError("Batch requires at least 1000 contiguous hourly candles")
    if any(bar.volume == 0 or bar.trades == 0 for bar in dataset.candles):
        raise ValueError("Unobserved liquidity: zero-volume or zero-trade candle")
    signals = TECHNIQUES[candidate].signal(Batch(dataset.candles, dataset.funding), None)
    if signals.typecode != "b" or len(signals) != len(dataset.candles) or set(signals) - {-1, 0, 1}:
        raise ValueError("Expected one signed-byte direction per bar, in {-1, 0, 1}")
    rwa = ":" in market.coin
    cost_cases = (
        (Decimal(9) if rwa else Decimal("4.5"), Decimal(2), True),
        (Decimal(27 if rwa else 9), Decimal(10), False),
    )

    def evaluate(start: int, end: int) -> Block:
        bars = dataset.candles[start:end]
        start_ms, end_ms = bars[0].start_ms, bars[-1].end_ms
        events = tuple(event for event in dataset.funding if start_ms <= event.time_ms < end_ms)

        def stats(fee: Decimal, slippage: Decimal, credit: bool) -> Statistics:
            result = simulate(
                bars,
                events,
                signals[start:end],
                sz_decimals=market.sz_decimals,
                fee_bps=fee,
                slippage_bps=slippage,
                credit_funding=credit,
            )
            return trade_statistics(result, bars, events, credit_funding=credit)

        base_case, stress_case = cost_cases
        return Block(start_ms, end_ms, stats(*base_case), stats(*stress_case))

    count = len(dataset.candles)
    full = evaluate(0, count)
    blocks = tuple(evaluate(count * i // 5, count * (i + 1) // 5) for i in range(5))
    return Trial(
        market.coin, candidate, full.base, full.stress, blocks, consistency_reasons(full.base, full.stress, blocks)
    )


def _plan(path: Path) -> tuple[str, str]:
    try:
        frozen, digest = _native.freeze_study(path.read_text(encoding="utf-8"))
    except ValueError as error:
        raise ValueError(f"Invalid study declaration: {error}") from error
    expected = {
        "version": 1,
        "id": "hourly-batch-parity",
        "declared_trials": len(MARKETS) * len(TECHNIQUES),
        "inherited_trials": None,
        "splitter": "five contiguous chronological blocks; reset capital per block",
        "cost_cases": ["base", "stress"],
        "delays": ["next open"],
        "controls": ["legacy batch parity", "sampled prefix and future perturbation"],
        "thresholds": {"market": "legacy batch consistency gate"},
        "grid": {"market": [market.coin for market in MARKETS], "candidate": list(TECHNIQUES)},
        "supplemental": [],
        "layers": {},
    }
    if json.loads(frozen) != expected:
        raise ValueError("Study declaration differs from the fixed hourly batch parity plan")
    return frozen, digest


def _dataset(content: bytes, market: Market, output: Path) -> Dataset:
    # The frozen loader accepts a path. Decode exactly the bytes used for the manifest hash.
    with TemporaryDirectory(dir=output) as directory:
        snapshot = Path(directory) / "dataset.json"
        snapshot.write_bytes(content)
        dataset = load_dataset(snapshot)
    if dataset.coin != market.coin or dataset.network != "mainnet":
        raise ValueError("Dataset market/network differs from declared input")
    return dataset


def _code_digest() -> str:
    quant = Path(__file__).parent
    techniques_file = techniques.__file__
    if techniques_file is None:
        raise ValueError("Cannot fingerprint the technique package")
    techniques_dir = Path(techniques_file).parent
    paths = [
        quant / f"{name}.py"
        for name in (
            "lab_batch",
            "batch",
            "candidates",
            "data",
            "experiment",
            "paper",
            "statistics",
            "strategy",
            "technique",
        )
    ]
    paths.extend(sorted(techniques_dir.glob("*.py")))
    paths.append(Path(_native.__file__))
    hashes = [hashlib.sha256(path.read_bytes()).hexdigest() for path in paths]
    return hashlib.sha256("".join(hashes).encode("ascii")).hexdigest()


def run_parity(plan: Path, cache: Path, output: Path) -> str:
    frozen, plan_digest = _plan(plan)
    declared_at_ms = time.time_ns() // 1_000_000
    evaluator_digest = _code_digest()
    output.mkdir(parents=True, exist_ok=False)
    (output / "declaration.json").write_text(frozen + "\n", encoding="utf-8")
    for directory in ("provenance", "legacy", "lab"):
        (output / directory).mkdir()

    cells = []
    inputs: dict[str, tuple[Market, str]] = {}
    files: dict[str, tuple[str, str]] = {}
    datasets: dict[str, Dataset] = {}
    dataset_hashes: dict[str, str] = {}
    common_window: tuple[int, int] | None = None
    for market in MARKETS:
        market_id = market.coin.replace(":", "-")
        source = cache / market.dataset_file
        record = {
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
            pass  # The runner records all cells for this absent dataset as unavailable.
        else:
            dataset = _dataset(content, market, output)
            window = (dataset.start_ms, dataset.end_ms)
            if common_window is not None and window != common_window:
                raise ValueError("All datasets must cover the same declared window")
            common_window = window
            digest = hashlib.sha256(content).hexdigest()
            provenance = output / "provenance" / f"{market_id}.json"
            provenance_bytes = _encode(
                {"market": market.coin, "dataset_file": market.dataset_file, "sha256": digest, "coverage_ms": window}
            ).encode("utf-8")
            provenance.write_bytes(provenance_bytes)
            record.update(
                content_sha256=digest,
                provenance_sha256=hashlib.sha256(provenance_bytes).hexdigest(),
                coverage_start_ms=window[0],
                coverage_end_ms=window[1],
            )
            files[market_id] = (str(source), str(provenance))
            datasets[market.coin] = dataset
            dataset_hashes[market.coin] = digest

        for candidate in TECHNIQUES:
            cell_id = f"{market_id}-{candidate}"
            inputs[cell_id] = (market, candidate)
            cells.append(
                {
                    "id": cell_id,
                    "dataset": record,
                    "config": {"plan_sha256": plan_digest, "technique": candidate, "sz_decimals": market.sz_decimals},
                }
            )

    def evaluate(cell_id: str, content: bytes, seed: str) -> str:
        market, candidate = inputs[cell_id]
        # Rust supplies the same bytes from which the cached Dataset was decoded.
        dataset = datasets[market.coin]
        if hashlib.sha256(content).hexdigest() != dataset_hashes[market.coin]:
            raise ValueError("Verified dataset differs from the decoded snapshot")
        trial = _evaluate_registered(dataset, market, candidate)
        causality = _causality(dataset, candidate, int(seed, 16))
        return _encode({"trial": _trial_bytes(trial), "causality": asdict(causality)})

    events = _native.run_offline_study(
        str(output / "study.sqlite3"), _encode(cells), files, evaluator_digest, declared_at_ms, evaluate
    )
    return _compare_results(events, inputs, datasets, output)


def _compare_results(
    events: list[str], inputs: dict[str, tuple[Market, str]], datasets: dict[str, Dataset], output: Path
) -> str:
    counts = dict(compared_trials=0, unavailable_trials=0)
    failures = []
    causality = []
    rows = []
    for raw in events:
        event = json.loads(raw)
        cell_id = event["cell_id"]
        market, candidate = inputs[cell_id]
        outcome: dict[str, Any] = event["outcome"]
        label = f"{market.coin} / {candidate}"
        dataset = datasets.get(market.coin)
        if dataset is None and outcome["status"] == "unavailable":
            counts["unavailable_trials"] += 1
            rows.append({"id": label, "n": 0, "score": None, "note": UNAVAILABLE})
            continue
        if dataset is None or outcome["status"] != "completed":
            reason = outcome.get("reason", "Missing legacy dataset")
            failures.append(f"{label}: {reason}")
            rows.append({"id": label, "n": 0, "score": None, "note": reason})
            continue

        trial = evaluate_trial(dataset, candidate, sz_decimals=market.sz_decimals)
        legacy_bytes = _trial_bytes(trial).encode("utf-8")
        lab_bytes = outcome["metrics"]["trial"].encode("utf-8")
        (output / "legacy" / f"{cell_id}.json").write_bytes(legacy_bytes)
        (output / "lab" / f"{cell_id}.json").write_bytes(lab_bytes)
        check = outcome["metrics"]["causality"]
        causality.append({"trial": label, **check})
        if legacy_bytes != lab_bytes or check["failure"] is not None:
            reason = "Trial bytes differ" if legacy_bytes != lab_bytes else "Causality check failed"
            failures.append(f"{label}: {reason}")
            rows.append({"id": label, "n": 0, "score": None, "note": reason})
        else:
            counts["compared_trials"] += 1
            rows.append(
                {
                    "id": label,
                    "n": trial.base.trades,
                    "score": str(trial.base.return_pct) if trial.base.trades else None,
                    "note": "; ".join(trial.reasons) or "Legacy market gate passed",
                }
            )
    (output / "comparison.json").write_text(
        _encode(
            {
                "study": "Hourly batch parity",
                "metric": "Base net return (%)",
                "sample_unit": "closed positions",
                "rows": rows,
            }
        ),
        encoding="utf-8",
    )
    summary = _encode(
        {
            **counts,
            "classification": "exploratory_reused_history",
            "live_eligible": False,
            "failures": failures,
            "causality": causality,
        }
    )
    (output / "summary.json").write_text(summary, encoding="utf-8")
    if failures:
        raise ValueError(f"Parity or causality failed for {len(failures)} trials; see {output / 'summary.json'}")
    if not counts["compared_trials"]:
        raise ValueError("No cached markets available for parity")
    return summary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        summary = run_parity(args.plan, args.cache, args.output)
    except (ValueError, OSError) as error:
        print(f"batch-parity: {error}", file=sys.stderr)
        return 2
    sys.stdout.write(summary)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
