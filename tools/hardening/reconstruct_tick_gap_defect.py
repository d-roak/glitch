"""Emit a synthetic reporting omission from the fixed tick summarizer."""

import argparse
import sys

FIELDS = ("max_receipt_gap_ms", "max_source_gap_ms")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("omitted_counter", choices=FIELDS)
    args = parser.parse_args()
    source = sys.stdin.read()
    field = args.omitted_counter
    removed = f'            "{field}": self.{field},\n'
    if source.count(removed) != 1:
        parser.error(f"unexpected fixed-source shape for {field}")
    sys.stdout.write(source.replace(removed, "", 1))


if __name__ == "__main__":
    main()
