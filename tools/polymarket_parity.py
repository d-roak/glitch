"""Compare Rust accounting output strings against seeded Python Decimal cases."""

import subprocess
import tempfile
from dataclasses import replace
from decimal import Decimal
from random import Random

from quant.polymarket import Book, Level, Market, complete_set, estimate_buy, fee_for

MANIFEST = "crates/glitch-polymarket/Cargo.toml"
CASES = 100_000
NOW_MS = 100


def quote(random: Random, market: Market, token: str, shares: Decimal) -> Book:
    prices = sorted(random.sample(range(1, 10000), random.randint(1, 4)))
    asks = tuple(
        Level(Decimal(price).scaleb(-4), Decimal(random.randrange(1, 10**12)).scaleb(-10)) for price in prices[:-1]
    ) + (Level(Decimal(prices[-1]).scaleb(-4), shares),)
    return Book(market.condition_id, token, NOW_MS, NOW_MS, (), asks)


def encode(book: Book) -> str:
    return ",".join(f"{level.price}:{level.size}" for level in book.asks)


def main() -> None:
    random = Random(175)
    base = Market(
        "BTC",
        "0x" + "a" * 64,
        "1",
        "2",
        0,
        300_000,
        Decimal(100),
        "chainlink_twap60",
        60,
        "b" * 64,
        Decimal("0.0001"),
        Decimal("0.01"),
        Decimal(0),
        0,
        True,
    )
    with tempfile.TemporaryFile(mode="w+t", encoding="ascii") as cases:
        for index in range(CASES):
            rate = Decimal(random.randrange(0, 10**18)).scaleb(-18) if index % 20 else Decimal(index % 3 == 0)
            market = replace(base, fee_rate=rate, fee_exponent=index % 5)
            quantity = Decimal(random.randrange(1, 10**24)).scaleb(-(18 if index % 2 else 13))
            price = Decimal(random.randrange(1, 10**24)).scaleb(-24)
            # Extremely small random prices can occasionally be outside the input domain.
            price = max(price, Decimal("1e-18"))
            shares = Decimal(random.randint(1, 10**5 if index % 2 else 10**14)).scaleb(-2)
            up = quote(random, market, "1", shares)
            down = quote(random, market, "2", shares)
            buffer = Decimal(random.randrange(0, 11)).scaleb(-2)
            fee = fee_for(market, quantity, price)
            buy = estimate_buy(market, up, shares, now_ms=NOW_MS)
            plan = complete_set(market, up, down, shares, now_ms=NOW_MS, buffer_per_share=buffer)
            floor = plan.net_floor if plan is not None else "-"
            expected = f"{fee}|{buy.notional}|{buy.fee}|{buy.total_cost}|{buy.limit_price}|{floor}"
            fields = (rate, market.fee_exponent, quantity, price, shares, encode(up), encode(down), buffer, expected)
            cases.write("\t".join(map(str, fields)) + "\n")
        cases.seek(0)
        subprocess.run(
            ["cargo", "run", "--quiet", "--release", "--frozen", "--manifest-path", MANIFEST, "--example", "parity"],
            stdin=cases,
            check=True,
        )
    print(f"{CASES:,} generated fee, depth and complete-set cases matched Python Decimal output")


if __name__ == "__main__":
    main()
