"""Generate deterministic, offline CPython decimal oracle vectors."""

import random
from decimal import ROUND_DOWN, ROUND_HALF_EVEN, Context, Decimal, DecimalException


def main() -> None:
    rng = random.Random(168)
    contexts = [Context(prec=precision, rounding=ROUND_HALF_EVEN) for precision in (28, 50, 60, 80)]
    wide = Context(prec=256, rounding=ROUND_HALF_EVEN)
    for index in range(1_000_000):
        context = contexts[index % len(contexts)]
        operation = (index // len(contexts)) % 11
        left = Decimal(f"{rng.randrange(-(10**30), 10**30)}e{rng.randrange(-35, 10)}")
        right = Decimal(f"{rng.randrange(-(10**30), 10**30)}e{rng.randrange(-35, 10)}")
        exponent = rng.randrange(-14, 15)
        if index % 29 == 0:
            left = Decimal("-0.0000")
        if operation in (4, 5):
            right = Decimal(f"1e{rng.randrange(-45, 40)}")
            exponent = int(right.as_tuple().exponent)
            context.rounding = ROUND_DOWN if operation == 4 else ROUND_HALF_EVEN
        try:
            if operation == 0:
                result = context.add(left, right)
            elif operation == 1:
                result = context.subtract(left, right)
            elif operation == 2:
                result = context.multiply(left, right)
            elif operation == 3:
                result = context.divide(left, right)
            elif operation in (4, 5):
                result = context.quantize(left, right)
            elif operation == 6:
                result = context.normalize(left)
            elif operation == 7:
                result = context.compare(left, right)
            elif operation == 8:
                result = left
            else:
                quantum = Decimal(f"1e{exponent}")
                if operation == 9:
                    result = wide.quantize(wide.multiply(left, right), quantum)
                else:
                    # For these operand sizes, 256 digits distinguish either
                    # side of a tie at the generated result quantum.
                    result = wide.quantize(wide.divide(left, right), quantum)
        except DecimalException:
            expected = "error"
        else:
            expected = str(result)
        finally:
            context.rounding = ROUND_HALF_EVEN
        print(context.prec, operation, left, right, exponent, expected, sep="\t")


if __name__ == "__main__":
    main()
