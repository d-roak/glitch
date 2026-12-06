"""Offline Python research commands."""

from __future__ import annotations

import argparse
from collections.abc import Sequence
from pathlib import Path

from quant.polymarket_research import run_scenarios


def add_polymarket_command(commands: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    command = commands.add_parser("research-polymarket", help="Run synthetic Polymarket accounting checks offline")
    command.add_argument("--output", type=Path, required=True)


def research_polymarket(output: Path) -> int:
    report = run_scenarios(output)
    print(f"Saved synthetic Polymarket scenarios to {output}; live_eligible=false")
    return 0 if report["checks_passed"] else 2


def main(arguments: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="glitch-lab", description="Offline Python research tools")
    commands = parser.add_subparsers(dest="command", required=True, metavar="COMMAND")
    add_polymarket_command(commands)
    args = parser.parse_args(arguments)
    return research_polymarket(args.output)
