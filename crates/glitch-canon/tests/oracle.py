"""Generate deterministic, offline CPython JSON parity cases in bounded batches."""

import hashlib
import json
import math
import random
import struct
from decimal import Decimal
from typing import Any


def main() -> None:
    rng = random.Random(169)
    edges = [0.0, -0.0, 1e-5, 1e16, 5e-324, 1e-4, 1e15, 1424953923781206.25]
    for exponent in range(-323, 309):
        power = float(f"1e{exponent}")
        edges.extend([power, math.nextafter(power, 0), math.nextafter(power, math.inf)])

    def sample(index: int) -> Any:
        if index < len(edges):
            value = edges[index]
        else:
            while True:
                (value,) = struct.unpack(">d", rng.randbytes(8))
                if math.isfinite(value):
                    break
        match rng.randrange(4):
            case 0:
                return value
            case 1:
                return [value, rng.randrange(-(2**63), 2**63), None, False]
            case 2:
                return {"\U0001f600": value, "\ue000": [True, '\x00\x7f\n"\\é'], "empty": []}
            case _:
                return [{"value": value, "amount": Decimal("-0.000")}, {}]

    for batch in range(1000):
        values = [sample(index) for index in range(batch * 1000, (batch + 1) * 1000)]
        ordered = json.dumps(values, default=str, allow_nan=False)
        sorted_pretty = json.dumps(values, default=str, indent=2, sort_keys=True, allow_nan=False) + "\n"
        print(
            hashlib.sha256(sorted_pretty.encode()).hexdigest(),
            hashlib.sha256(ordered.encode()).hexdigest(),
            ordered,
            sep="\t",
        )


if __name__ == "__main__":
    main()
