"""Offline lookahead checks for deterministic, row-aligned feature functions."""

from collections.abc import Callable, Sequence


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
