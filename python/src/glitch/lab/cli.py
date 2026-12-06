"""Offline console entry point for the native research tools."""

import sys

from glitch import _native


def main() -> int:
    try:
        output = _native.lab_main(sys.argv[1:])
    except ValueError as error:
        print(f"glitch-lab: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(output.encode("utf-8"))
    return 0
