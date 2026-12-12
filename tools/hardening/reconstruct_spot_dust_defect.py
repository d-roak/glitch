import argparse
import sys

EDITS = {
    "unknown-direction": '        "Spot Dust Conversion",\n',
    "missing-spot-guard": (
        '    if direction == "Spot Dust Conversion" and not (coin.startswith("@") or "/" in coin):\n'
        '        raise ValueError("Spot Dust Conversion direction requires an explicitly identified spot market")\n'
    ),
}


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Emit a synthetic regression from the fixed whale analyzer on standard input."
    )
    parser.add_argument("defect", choices=EDITS)
    args = parser.parse_args()
    source = sys.stdin.read()
    removed = EDITS[args.defect]
    if source.count(removed) != 1:
        parser.error(f"unexpected fixed-source shape for {args.defect}")
    sys.stdout.write(source.replace(removed, "", 1))


if __name__ == "__main__":
    main()
