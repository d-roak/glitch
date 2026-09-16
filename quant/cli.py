"""Explicit, read-only operator commands."""

from __future__ import annotations

import argparse
import json
from collections.abc import Sequence
from decimal import Decimal
from pathlib import Path

from quant.batch import run_batch
from quant.config import load_wallet_config
from quant.data import ENDPOINTS, INTERVAL_MS, fetch_dataset, save_dataset
from quant.experiment import write_experiment
from quant.forward import evaluate_study
from quant.observe import collect_observation, collect_series
from quant.screen import screen_rwa
from quant.wallet import observed_costs, wallet_status


def _milliseconds(value: str) -> int:
    try:
        parsed = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError("expected a Unix timestamp in milliseconds") from error
    if parsed < 0:
        raise argparse.ArgumentTypeError("expected a nonnegative Unix timestamp in milliseconds")
    return parsed


def parser() -> argparse.ArgumentParser:
    result = argparse.ArgumentParser(prog="glitch", description="Hyperliquid algorithm research tools")
    commands = result.add_subparsers(dest="command", required=True)
    fetch = commands.add_parser("fetch-dataset", help="Fetch public candles and funding, then validate and save them")
    fetch.add_argument("--network", choices=sorted(ENDPOINTS), default="mainnet")
    fetch.add_argument("--coin", required=True, help="Perpetual symbol, for example BTC or xyz:GOLD")
    fetch.add_argument("--interval", choices=sorted(INTERVAL_MS), required=True)
    fetch.add_argument("--start-ms", type=_milliseconds, required=True)
    fetch.add_argument("--end-ms", type=_milliseconds, required=True)
    fetch.add_argument("--output", type=Path, required=True)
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
