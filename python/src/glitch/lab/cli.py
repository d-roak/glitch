"""Offline console entry point for the native research tools."""

import sys
from pathlib import Path

from glitch import _native


def main() -> int:
    try:
        match sys.argv[1:]:
            case ["batch-parity", plan, cache, destination]:
                from quant.lab_batch import run_parity

                output = run_parity(Path(plan), Path(cache), Path(destination))
            case ["batch-parity", *_]:
                raise ValueError("Usage: glitch-lab batch-parity PLAN CACHE OUTPUT")
            case args:
                output = _native.lab_main(args)
                if args in ([], ["-h"], ["--help"]):
                    output += "       glitch-lab batch-parity PLAN CACHE OUTPUT (Glitch quant checkout)\n"
    except (ValueError, OSError) as error:
        print(f"glitch-lab: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(output.encode("utf-8"))
    return 0
