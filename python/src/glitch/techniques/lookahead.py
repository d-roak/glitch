"""Offline lookahead checks for deterministic, row-aligned feature functions."""

from collections.abc import Callable, Sequence
from random import Random

from glitch._native import causal_difference


def assert_causal[Row, Feature](
    feature: Callable[[Sequence[Row]], Sequence[Feature]],
    rows: Sequence[Row],
    perturb: Callable[[Row], Row],
) -> None:
    """Compare every prefix after truncation and after perturbing its future.

    Provide immutable rows in strictly increasing availability order, grouping
    simultaneous observations into one row. Outputs must be row-aligned and
    equality-comparable. Use several fixtures and perturbations to exercise
    conditional behavior.
    """
    if len(rows) < 2:
        raise ValueError("lookahead checks require at least two rows")
    fixture = tuple(rows)
    changed = tuple(perturb(row) for row in fixture)
    if any(before == after for before, after in zip(fixture, changed, strict=True)):
        raise ValueError("perturbation must change each fixture row")
    baseline = tuple(feature(fixture))
    if len(baseline) != len(fixture):
        raise AssertionError("feature output must align with input rows")
    for stop in range(1, len(fixture)):
        prefix = fixture[:stop]
        perturbed = tuple(feature(prefix + changed[stop:]))
        truncated = tuple(feature(prefix))
        if len(perturbed) != len(fixture) or truncated != baseline[:stop] or perturbed[:stop] != baseline[:stop]:
            raise AssertionError(f"feature output depends on future rows at cutoff {stop - 1}")


class LookaheadError(AssertionError):
    def __init__(self, technique: str, t_ms: int, first_diff: int, reason: str = "future dependency") -> None:
        self.technique = technique
        self.t_ms = t_ms
        self.first_diff = first_diff
        super().__init__(f"{technique}: {reason} at {t_ms} ms (output index {first_diff})")


def perturb_future[Row](
    data: Sequence[Row],
    t_ms: int,
    rng: Random,
    available_ms: Callable[[Row], int],
    replace: Callable[[Row, Random], Row],
) -> tuple[Row, ...]:
    """Change every future record while sharing the unchanged immutable prefix.

    The caller supplies replacements appropriate to the input schema. Preserve
    timestamps and stream keys so the same decisions can be compared. For
    candles, preserve the interval boundaries and OHLC ordering. For funding,
    preserve the hourly slots. For books, preserve the receipt timestamp and
    keep the replacement uncrossed.
    """
    result = []
    for row in data:
        available = available_ms(row)
        if available > t_ms:
            changed = replace(row, rng)
            if changed == row or available_ms(changed) != available:
                raise ValueError("perturbation must change the row and preserve its availability")
            result.append(changed)
        else:
            result.append(row)
    return tuple(result)


def check_warmup[Output](
    technique: str,
    decisions: Sequence[int],
    outputs: Sequence[Output],
    warmup: int,
    *,
    is_flat: Callable[[Output], bool] = lambda output: output is None or output == 0,
) -> None:
    """Reject active output in the declared number of warm-up decisions.

    Supply a flat predicate for structured outputs such as Forecast.
    """
    if not 0 <= warmup <= len(decisions) or len(decisions) != len(outputs):
        raise ValueError("invalid warm-up or unaligned output")
    for index in range(warmup):
        if not is_flat(outputs[index]):
            raise LookaheadError(technique, decisions[index], index, "active output during warm-up")


def check_causal[Row, Output](
    technique: str,
    evaluate: Callable[[Sequence[Row]], Sequence[Output]],
    data: Sequence[Row],
    decisions: Sequence[int],
    available_ms: Callable[[Row], int],
    replace: Callable[[Row, Random], Row],
    *,
    warmup: int,
    probes: int,
    seed: int,
) -> tuple[int, ...]:
    """Test deterministic, row-aligned output on full, perturbed and truncated data.

    Evaluate must return immutable values aligned with the decisions available
    in its input. The first, last and both sides of the warm-up boundary are
    always checked. Use close availability for candles and receipt availability
    for books, including any declared delay. When the next open coincides with
    a close, funding timestamped at that open is still hidden for that decision.
    A pass is evidence for the supplied fixture and probes.
    """
    times = list(decisions)
    if len(times) < 2 or not 0 <= warmup < len(times):
        raise ValueError("require two decisions and at least one decision after warm-up")
    mandatory = {0, len(times) - 1, warmup}
    if warmup:
        mandatory.add(warmup - 1)
    if not len(mandatory) <= probes <= len(times):
        raise ValueError("probe count must cover mandatory decisions and fit the fixture")
    rng = Random(f"{technique}:{seed}")
    optional = [index for index in range(len(times)) if index not in mandatory]
    selected = sorted(mandatory.union(rng.sample(optional, probes - len(mandatory))))
    rows = tuple(data)
    if not any(available_ms(row) > times[0] for row in rows):
        raise ValueError("causality fixture must have data after its first decision")

    def run(cutoff: int | None = None, truncated: bool = False) -> tuple[Output, ...]:
        if cutoff is None:
            return tuple(evaluate(rows))
        if truncated:
            return tuple(evaluate(tuple(row for row in rows if available_ms(row) <= cutoff)))
        return tuple(evaluate(perturb_future(rows, cutoff, rng, available_ms, replace)))

    difference = causal_difference(times, selected, run)
    if difference is not None:
        raise LookaheadError(technique, *difference)
    return tuple(times[index] for index in selected)
