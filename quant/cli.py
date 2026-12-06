"""Explicit, read-only operator commands."""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from collections.abc import Sequence
from dataclasses import asdict
from datetime import UTC, datetime
from decimal import Decimal
from pathlib import Path

from quant.account import AccountSnapshotError, read_native_equity
from quant.batch import run_batch
from quant.carry_experiment import run_carry
from quant.config import load_wallet_config
from quant.data import ENDPOINTS, INTERVAL_MS, fetch_dataset, load_dataset, save_dataset
from quant.ema3 import evaluate_ema3
from quant.ema_vwap import run_study as run_ema_vwap
from quant.ema_vwap_preview import public_preview
from quant.execution import OrderJournal, SubmissionError
from quant.experiment import write_experiment
from quant.forward import evaluate_study
from quant.ibs import run_ibs
from quant.observe import collect_observation, collect_series
from quant.pair_experiment import run_pairs
from quant.parity import cutover_report
from quant.polymarket_research import run_scenarios
from quant.replication import run_replication
from quant.screen import screen_rwa
from quant.session_baseline import session_baseline
from quant.strategy_catalog import evaluate, strategies
from quant.tick_probe import evaluate_ticks
from quant.tick_quality import summarize_ticks
from quant.ticks import capture_ticks
from quant.unit_carry import run_unit_carry
from quant.wallet import observed_costs, wallet_status
from quant.whale_study import write_study


def _milliseconds(value: str) -> int:
    try:
        parsed = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError("expected a Unix timestamp in milliseconds") from error
    if parsed < 0:
        raise argparse.ArgumentTypeError("expected a nonnegative Unix timestamp in milliseconds")
    return parsed


def parser() -> argparse.ArgumentParser:
    result = argparse.ArgumentParser(prog="glitch", description="Hyperliquid and Polymarket research tools")
    commands = result.add_subparsers(dest="command", required=True)
    parity = commands.add_parser("parity", help="Inspect offline migration evidence")
    parity_commands = parity.add_subparsers(dest="parity_command", required=True)
    report = parity_commands.add_parser("report", help="Print a module cut-over checklist from a source checkout")
    report.add_argument("module")
    report.add_argument("--root", type=Path, default=Path("."))
    commands.add_parser("strategies", help="List single-instrument signal rules")
    signals = commands.add_parser("strategy-signals", help="Export signals from a validated dataset")
    signals.add_argument("--dataset", type=Path, required=True)
    signals.add_argument("--strategy", choices=[rule.name for rule in strategies()], required=True)
    preview = commands.add_parser("preview-ema-vwap", help="Read the latest completed BTC EMA/VWAP signal")
    preview.add_argument("--network", choices=sorted(ENDPOINTS), required=True)
    baseline = commands.add_parser("daily-baseline", help="Inspect first-seen default-venue Hyperliquid equity")
    baseline.add_argument("--network", choices=sorted(ENDPOINTS), required=True)
    baseline.add_argument("--account-address", required=True, help="Public account address")
    baseline.add_argument("--journal", type=Path, required=True)
    baseline.add_argument(
        "--session-baseline", action="store_true", help="Allow first-seen equity for the current UTC day"
    )
    whales = commands.add_parser("research-whales", help="Analyze a verified public-wallet capture offline")
    whales.add_argument("--capture", type=Path, required=True)
    whales.add_argument("--output", type=Path, required=True)
    polymarket = commands.add_parser("research-polymarket", help="Run synthetic Polymarket accounting checks offline")
    polymarket.add_argument("--output", type=Path, required=True)
    ticks = commands.add_parser("capture-ticks", help="Record bounded public WebSocket ticks without wallet access")
    ticks.add_argument("--output", type=Path, required=True)
    ticks.add_argument("--seconds", type=int, default=3600)
    quality = commands.add_parser("summarize-ticks", help="Validate a finalized tick recording offline")
    quality.add_argument("--capture", type=Path, required=True)
    quality.add_argument("--output", type=Path, required=True)
    probe = commands.add_parser("research-ticks", help="Run the fixed delayed-imbalance quote diagnostic offline")
    probe.add_argument("--capture", type=Path, required=True)
    probe.add_argument("--output", type=Path, required=True)
    ema_vwap = commands.add_parser("research-ema-vwap", help="Run the frozen BTC 3m EMA/VWAP study offline")
    ema_vwap.add_argument("--output", type=Path, required=True)
    ema_input = ema_vwap.add_mutually_exclusive_group(required=True)
    ema_input.add_argument("--dataset", type=Path, help="Cached mainnet BTC 3m candles and hourly funding")
    ema_input.add_argument("--replay", action="store_true", help="Recompute and verify the saved study offline")
    ibs = commands.add_parser("research-ibs", help="Test fixed daily BTC/ETH/SOL relative reversal from cached data")
    ibs.add_argument("--data-root", type=Path, default=Path("."))
    ibs.add_argument("--output", type=Path, required=True)
    ibs.add_argument("--replay", action="store_true", help="Validate saved results offline without rewriting files")
    carry = commands.add_parser("research-carry", help="Test fixed HYPE spot/perpetual carry without wallet or orders")
    carry.add_argument("--output", type=Path, required=True)
    carry.add_argument(
        "--replay", action="store_true", help="Validate the frozen study offline without exchange requests"
    )
    unit_carry = commands.add_parser(
        "research-unit-carry", help="Test fixed BTC/UBTC and ETH/UETH carry using cached perpetual funding"
    )
    unit_carry.add_argument("--data-root", type=Path, default=Path("."))
    unit_carry.add_argument("--output", type=Path, required=True)
    unit_carry.add_argument("--replay", action="store_true", help="Validate saved results offline without requests")
    unit_carry.add_argument(
        "--sol-only", action="store_true", help="Run the separately declared SOL/USOL extension only"
    )
    fetch = commands.add_parser("fetch-dataset", help="Fetch public candles and funding, then validate and save them")
    fetch.add_argument("--network", choices=sorted(ENDPOINTS), default="mainnet")
    fetch.add_argument("--coin", required=True, help="Perpetual symbol, for example BTC or xyz:GOLD")
    fetch.add_argument("--interval", choices=sorted(INTERVAL_MS), required=True)
    fetch.add_argument("--start-ms", type=_milliseconds, required=True)
    fetch.add_argument("--end-ms", type=_milliseconds, required=True)
    fetch.add_argument("--output", type=Path, required=True)
    ema3 = commands.add_parser("evaluate-ema3", help="Evaluate a frozen EMA(3) signal from a local candle archive")
    ema3.add_argument("--dataset", type=Path, required=True)
    ema3.add_argument("--as-of-ms", type=_milliseconds, required=True)
    research = commands.add_parser("research", help="Evaluate fixed candidates on a chronological holdout")
    research.add_argument("--dataset", type=Path, required=True)
    research.add_argument("--sz-decimals", type=int, required=True)
    research.add_argument("--fee-bps", type=Decimal, default=Decimal("4.5"))
    research.add_argument("--output", type=Path, required=True)
    screen = commands.add_parser("screen-rwa", help="Screen a fixed set of stock, index and commodity perps")
    screen.add_argument("--output", type=Path, required=True)
    screen.add_argument("--hours", type=int, default=4800)
    screen.add_argument(
        "--resume", action="store_true", help="Retry incomplete markets using the original fixed window"
    )
    batch = commands.add_parser("research-batch", help="Compare fixed strategies across saved crypto and RWA history")
    batch.add_argument("--data-root", type=Path, default=Path("."))
    batch.add_argument("--output", type=Path, required=True)
    replication = commands.add_parser(
        "research-replication", help="Replicate frozen published rules on cached data only"
    )
    replication.add_argument("--data-root", type=Path, default=Path("."))
    replication.add_argument("--output", type=Path, required=True)
    replication.add_argument(
        "--replay", action="store_true", help="Recompute and validate every saved artifact offline"
    )
    pairs = commands.add_parser("research-pairs", help="Run fixed five-minute relative-value research without orders")
    pairs.add_argument("--output", type=Path, required=True)
    pairs.add_argument("--hours", type=int, default=336, help="Frozen history window, 168 to 336 hours (default: 336)")
    pairs.add_argument(
        "--replay", action="store_true", help="Validate every saved result offline without changing files"
    )
    observe = commands.add_parser("observe", help="Append one public book, oracle and closed-history observation")
    observe.add_argument("--network", choices=sorted(ENDPOINTS), default="mainnet")
    observe.add_argument("--output", type=Path, required=True)
    series = commands.add_parser("observe-series", help="Collect a bounded hourly public series in the foreground")
    series.add_argument("--network", choices=sorted(ENDPOINTS), default="mainnet")
    series.add_argument("--output", type=Path, required=True)
    series.add_argument("--samples", type=int, required=True, help="Number of hourly snapshots, from 1 to 2161")
    forward = commands.add_parser(
        "evaluate-forward", help="Replay a predeclared study offline; never grant live eligibility"
    )
    forward.add_argument("--study", type=Path, required=True)
    forward.add_argument("--output", type=Path, required=True)
    for name in ("wallet-status", "wallet-costs"):
        wallet = commands.add_parser(name, help="Read public wallet balances or observed costs")
        wallet.add_argument("--config", type=Path, default=Path("state/wallet.json"))
        wallet.add_argument("--output", type=Path)
        if name == "wallet-costs":
            wallet.add_argument("--start-ms", type=_milliseconds, required=True)
            wallet.add_argument("--end-ms", type=_milliseconds, required=True)
    return result


def main(arguments: Sequence[str] | None = None) -> int:
    args = parser().parse_args(arguments)
    if args.command == "parity":
        try:
            report = cutover_report(args.root, args.module)
        except (OSError, ValueError) as error:
            print(f"Parity report unavailable: {error}", file=sys.stderr)
            return 2
        print(json.dumps(report, indent=2))
        return 0 if report["ready"] else 2
    if os.environ.get("GLITCH_SHADOW") == "1":
        print(f"Shadow mode is unavailable for {args.command}", file=sys.stderr)
        return 2
    if args.command == "evaluate-ema3":
        signal = evaluate_ema3(load_dataset(args.dataset), as_of_ms=args.as_of_ms)
        print(json.dumps(asdict(signal), indent=2, default=str, allow_nan=False))
        return 0
    if args.command == "strategies":
        print(json.dumps([asdict(rule) for rule in strategies()], indent=2))
        return 0
    if args.command == "strategy-signals":
        signals = evaluate(load_dataset(args.dataset), args.strategy)
        print(json.dumps({"strategy": args.strategy, "signals": [asdict(row) for row in signals]}, indent=2))
        return 0
    if args.command == "preview-ema-vwap":
        report = {"strategy": "ema_vwap_3", "network": args.network, "coin": "BTC", "live_eligible": False}
        report.update(asdict(public_preview(args.network)))
        print(json.dumps(report, indent=2, default=str, allow_nan=False))
        return 0
    if args.command == "daily-baseline":
        try:
            journal = OrderJournal(
                args.journal, network=args.network, account_address=args.account_address, daemon=True
            )
            try:
                equity, clock = read_native_equity(network=journal.network, account_address=journal.account_address)
                now = datetime.now(UTC)
                clock.check(now=now, monotonic_now=time.monotonic(), maximum_age=5)
                session = session_baseline(
                    journal, equity, at=clock.exchange_at, now=now, allow_create=args.session_baseline
                )
            finally:
                journal.close()
        except (AccountSnapshotError, SubmissionError) as error:
            print(f"Daily baseline unavailable: {error}")
            return 2
        print(
            json.dumps(
                {
                    "venue": "hyperliquid",
                    "scope": "first_seen_session",
                    "live_eligible": False,
                    "utc_day": session.first_seen_at.date().isoformat(),
                    "first_seen_at": session.first_seen_at.isoformat(),
                    "first_seen_equity": str(session.first_seen_equity),
                    "observed_at": clock.exchange_at.isoformat(),
                    "observed_equity": str(equity),
                    "equity_change": str(session.equity_change),
                },
                indent=2,
            )
        )
        return 0
    if args.command == "research-whales":
        report = write_study(args.capture, args.output)
        print(json.dumps(report, indent=2, allow_nan=False))
        return 0 if report["analysis_complete"] else 2
    if args.command == "research-polymarket":
        report = run_scenarios(args.output)
        print(f"Saved synthetic Polymarket scenarios to {args.output}; live_eligible=false")
        return 0 if report["checks_passed"] else 2
    if args.command == "capture-ticks":
        summary = capture_ticks(args.output, seconds=args.seconds)
        print(json.dumps(summary, indent=2, allow_nan=False))
        return 0 if summary["complete"] else 2
    if args.command in ("summarize-ticks", "research-ticks"):
        if (
            args.output.exists()
            or any(path.is_symlink() for path in (args.output, *args.output.parents))
            or not args.output.parent.is_dir()
        ):
            raise ValueError("Tick analysis output must be a new file in an existing directory without symlinks")
        report = summarize_ticks(args.capture) if args.command == "summarize-ticks" else evaluate_ticks(args.capture)
        with args.output.open("x", encoding="utf-8") as handle:
            handle.write(json.dumps(report, indent=2, allow_nan=False) + "\n")
        print(f"Saved {args.command} to {args.output}; live_eligible=false")
        return 0
    if args.command == "research-ema-vwap":
        summary = run_ema_vwap(args.output, cache=args.dataset, replay=args.replay)
        print(json.dumps(summary, indent=2, default=str, allow_nan=False))
        return 0
    if args.command == "research-ibs":
        summary = run_ibs(args.data_root, args.output, replay=args.replay)
        print(json.dumps(summary, indent=2, default=str, allow_nan=False))
        return 0 if summary["complete"] else 2
    if args.command == "research-unit-carry":
        summary = run_unit_carry(args.data_root, args.output, replay=args.replay, sol_only=args.sol_only)
        print(json.dumps(summary, indent=2, default=str, allow_nan=False))
        return 0 if summary["complete"] else 2
    if args.command == "research-carry":
        report = run_carry(args.output, replay=args.replay)
        print(json.dumps(report, indent=2, default=str, allow_nan=False))
        return 2 if report["status"] == "untestable" else 0
    if args.command == "research-replication":
        print(json.dumps(run_replication(args.data_root, args.output, replay=args.replay), indent=2, allow_nan=False))
        return 0
    if args.command == "research-pairs":
        print(json.dumps(run_pairs(args.output, hours=args.hours, replay=args.replay), indent=2, allow_nan=False))
        return 0
    if args.command == "evaluate-forward":
        if args.output.exists() or args.output.is_symlink() or not args.output.parent.is_dir():
            raise ValueError("Evaluation output must be a new file in an existing directory")
        report = evaluate_study(args.study)
        with args.output.open("x", encoding="utf-8") as handle:
            handle.write(json.dumps(report, indent=2, allow_nan=False) + "\n")
        print(f"Saved offline forward evaluation to {args.output}; live_eligible=false")
        return 0
    if args.command == "observe-series":
        series = collect_series(args.output, network=args.network, samples=args.samples)
        print(json.dumps(series, indent=2))
        return 0 if series["complete"] else 2
    if args.command == "observe":
        observation = collect_observation(args.output, network=args.network)
        print(json.dumps(observation, indent=2))
        return 0 if observation["complete"] else 2
    if args.command == "research-batch":
        print(json.dumps(run_batch(args.data_root, args.output), indent=2))
        return 0
    if args.command in ("wallet-status", "wallet-costs"):
        config = load_wallet_config(args.config)
        if args.command == "wallet-status":
            wallet_report = wallet_status(config.network, config.address)
        else:
            wallet_report = observed_costs(config.network, config.address, args.start_ms, args.end_ms)
        encoded = json.dumps(wallet_report, indent=2, allow_nan=False) + "\n"
        if args.output is not None:
            with args.output.open("x", encoding="utf-8") as handle:
                handle.write(encoded)
            print(f"Saved {args.command} report to {args.output}")
        else:
            print(encoded, end="")
        return 0
    if args.command == "screen-rwa":
        summary = screen_rwa(args.output, hours=args.hours, resume=args.resume)
        print(json.dumps(summary, indent=2))
        return 0
    if args.command == "research":
        report = write_experiment(args.dataset, args.output, sz_decimals=args.sz_decimals, fee_bps=args.fee_bps)
        print(f"{report['coin']}: {report['decision']}; selected={report['selected_candidate']}; report={args.output}")
        return 0
    if args.command != "fetch-dataset":
        raise ValueError(f"Unsupported command: {args.command}")
    if not args.output.parent.is_dir():
        raise ValueError(f"Output directory does not exist: {args.output.parent}")
    dataset = fetch_dataset(
        network=args.network,
        coin=args.coin,
        interval=args.interval,
        start_ms=args.start_ms,
        end_ms=args.end_ms,
    )
    save_dataset(dataset, args.output)
    print(f"Saved {len(dataset.candles)} candles and {len(dataset.funding)} funding events to {args.output}")
    return 0
