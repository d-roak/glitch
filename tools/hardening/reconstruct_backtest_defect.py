import argparse
import sys

EDITS = {
    "invalid-close": (
        (
            "        if not isfinite(float(candle.close)) or candle.close <= 0:\n"
            '            raise ValueError("expected finite positive close prices")\n',
            "",
        ),
    ),
    "invalid-signal": (
        (
            "    if not all(isfinite(signal) and -1 <= signal <= 1 for signal in signals):\n"
            '        raise ValueError("expected finite signals in [-1, 1]")\n',
            "",
        ),
    ),
    "timestamp-gap": (
        (
            "        if i and candle.start_ms != candles[i - 1].end_ms:\n"
            '            raise ValueError("expected contiguous candles in chronological order")\n',
            "",
        ),
    ),
    "unaligned-length": (
        (
            "    if len(candles) < 2 or len(signals) != len(candles):",
            "    signals = signals[:len(candles)]\n    if len(candles) < 2 or len(signals) != len(candles):",
        ),
    ),
    "insolvency-recovery": (
        (
            "target_notional = signals[i] * capital",
            "target_notional = carried_notional if capital <= 0 else signals[i] * capital",
        ),
        (
            "if capital - traded_notional * cost_rate <= 0:",
            "if capital > 0 and capital - traded_notional * cost_rate <= 0:",
        ),
        ("if not isfinite(next_capital) or next_capital <= 0:", "if not isfinite(next_capital):"),
    ),
    "terminal-cost": (("            next_capital -= abs(carried_notional) * cost_rate\n", ""),),
    "undefined-metric": (
        (
            "sharpe = mean(returns) / deviation * sqrt(periods_per_year) if deviation > 0 else 0.0",
            'sharpe = mean(returns) / deviation * sqrt(periods_per_year) if deviation > 0 else float("nan")',
        ),
        ("if not isfinite(sharpe) or not isfinite(turnover):", "if not isfinite(turnover):"),
    ),
}


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Emit a synthetic regression from the fixed backtest source on standard input."
    )
    parser.add_argument("defect", choices=EDITS)
    args = parser.parse_args()
    source = sys.stdin.read()
    for before, after in EDITS[args.defect]:
        if source.count(before) != 1:
            parser.error(f"unexpected fixed-source shape for {args.defect}")
        source = source.replace(before, after, 1)
    sys.stdout.write(source)


if __name__ == "__main__":
    main()
