"""Offline console entry point for research tools."""

import argparse
import sys
from collections.abc import Sequence
from pathlib import Path

from glitch import _native

_SCENARIO_COMMAND = "research-polymarket"


def _research_polymarket(arguments: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(
        prog=f"glitch-lab {_SCENARIO_COMMAND}",
        description="Run synthetic Polymarket accounting checks offline",
        allow_abbrev=False,
    )
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(arguments)

    # The scenario generator is part of the research checkout, not the native wheel.
    try:
        from quant.polymarket_research import run_scenarios
    except ModuleNotFoundError as error:
        if error.name not in {"quant", "quant.polymarket_research"}:
            raise
        parser.error("this command requires the Glitch research checkout (run with uv run glitch-lab)")

    try:
        report = run_scenarios(args.output)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(f"Saved synthetic Polymarket scenarios to {args.output}; live_eligible=false")
    return 0 if report["checks_passed"] else 2


def main(arguments: Sequence[str] | None = None) -> int:
    argv = list(sys.argv[1:] if arguments is None else arguments)
    if argv and argv[0] == _SCENARIO_COMMAND:
        return _research_polymarket(argv[1:])
    try:
        output = _native.lab_main(argv)
    except ValueError as error:
        print(f"glitch-lab: {error}", file=sys.stderr)
        return 2
    if not argv or argv in (["--help"], ["-h"]):
        output += f"       glitch-lab {_SCENARIO_COMMAND} --output PATH (research checkout)\n"
    sys.stdout.buffer.write(output.encode("utf-8"))
    return 0
