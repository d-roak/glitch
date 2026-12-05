"""Generate or replay deterministic legacy vectors. Run from the repository root."""

import argparse
import json
import random
import sys
from collections.abc import Iterable, Iterator
from concurrent.futures import ThreadPoolExecutor
from decimal import Decimal
from pathlib import Path
from typing import TypedDict


class Vector(TypedDict):
    id: str
    fn: str
    input: dict[str, int]
    expected: dict[str, str]


MODULE = "polymarket"
FUNCTION = "quant.polymarket.fee_for"


def canonical(value: object) -> str:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False)


def evaluate(inputs: dict[str, int]) -> dict[str, str]:
    from quant.polymarket import Market, fee_for

    if set(inputs) != {"share_cents", "price_ticks", "rate_bps", "exponent"}:
        raise ValueError("Invalid fee fixture fields")
    if any(type(value) is not int for value in inputs.values()):
        raise ValueError("Expected integer fee fixture inputs")
    shares = inputs["share_cents"]
    price = inputs["price_ticks"]
    rate = inputs["rate_bps"]
    exponent = inputs["exponent"]
    if not (0 < shares <= 1_000_000 and 0 <= price < 10_000 and 0 <= rate <= 10_000 and 0 <= exponent <= 2):
        raise ValueError("Invalid fee fixture inputs")
    market = Market(
        asset="BTC",
        condition_id="0x" + "0" * 64,
        up_token="1",
        down_token="2",
        start_ms=1,
        end_ms=300_001,
        strike=Decimal(1),
        oracle="chainlink_twap60",
        twap_seconds=60,
        rule_hash="0" * 64,
        tick_size=Decimal("0.0001"),
        min_shares=Decimal(1),
        fee_rate=Decimal(rate).scaleb(-4),
        fee_exponent=exponent,
        up_inclusive=True,
    )
    try:
        fee = fee_for(market, Decimal(shares).scaleb(-2), Decimal(price).scaleb(-4))
    except ValueError as error:
        if price == 0 and str(error) == "price must be positive":
            return {"error": "invalid_price"}
        raise
    return {"fee": format(fee, "f")}


def generate(seed: int, count: int) -> Iterator[Vector]:
    if count < 1:
        raise ValueError("count must be positive")
    rng = random.Random(seed)
    edge_cases = ((1, 5000, 1, 0), (1, 0, 1, 0), (1, 1, 0, 2), (100, 5000, 1000, 1))
    for index in range(count):
        if index < len(edge_cases):
            shares, price, rate, exponent = edge_cases[index]
        else:
            # random() has a seeded sequence compatibility guarantee; use power-of-two
            # mantissa extraction and integer modulo for bounded fixture inputs.
            shares = 1 + int(rng.random() * 2**53) % 1_000_000
            price = 1 + int(rng.random() * 2**53) % 9999
            rate = int(rng.random() * 2**53) % 10_001
            exponent = int(rng.random() * 2**53) % 3
        inputs = dict(share_cents=shares, price_ticks=price, rate_bps=rate, exponent=exponent)
        yield {"id": f"fee-{index:06}", "fn": FUNCTION, "input": inputs, "expected": evaluate(inputs)}


def replay_one(vector: Vector) -> str:
    if set(vector) != {"id", "fn", "input", "expected"} or vector["fn"] != FUNCTION:
        raise ValueError("Invalid vector schema or unknown function")
    actual = evaluate(vector["input"])
    if canonical(actual) != canonical(vector["expected"]):
        raise ValueError(f"{vector['id']}: expected {vector['expected']}, actual {actual}")
    return canonical({"id": vector["id"], "result": actual})


def replay(vectors: Iterable[Vector], *, parallel: bool) -> Iterator[str]:
    if parallel:
        with ThreadPoolExecutor(max_workers=4) as executor:
            yield from executor.map(replay_one, vectors)
    else:
        yield from map(replay_one, vectors)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("module", choices=[MODULE])
    parser.add_argument("--seed", type=int, default=167)
    parser.add_argument("--count", type=int, default=100_000)
    parser.add_argument("--replay", type=Path)
    parser.add_argument("--parallel", action="store_true")
    args = parser.parse_args()
    if args.replay:
        with args.replay.open(encoding="utf-8") as source:
            for line in replay(map(json.loads, source), parallel=args.parallel):
                print(line)
    else:
        for vector in generate(args.seed, args.count):
            print(canonical(vector))


if __name__ == "__main__":
    if not __package__:
        sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
    main()
