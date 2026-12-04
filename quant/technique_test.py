from array import array
from collections.abc import Callable
from decimal import Decimal

import pytest

from quant.technique import CausalityFailure, CausalityReport, check_batch_causality

Batch = tuple[Decimal, ...]
BATCH = tuple(map(Decimal, ("2", "3", "1", "2")))


def prefix(stop: int) -> Batch:
    return BATCH[:stop]


def altered(stop: int) -> Batch:
    return BATCH[:stop] + tuple(value + 17 for value in BATCH[stop:])


def causal(batch: Batch) -> array[int]:
    return array("b", (int(value > 2) for value in batch))


def next_bar(batch: Batch) -> array[int]:
    return causal(batch[1:] + (Decimal(0),))


def depends_on_future_value(batch: Batch) -> array[int]:
    # The truncated probe matches at t, but the perturbed suffix flips t.
    return array("b", (int(value > 10 or batch[-1] > 10) for value in batch))


@pytest.mark.parametrize(
    ("run", "failure"),
    [
        (causal, None),
        (next_bar, CausalityFailure(index=0, probe="prefix", baseline=1, observed=0)),
        (depends_on_future_value, CausalityFailure(index=0, probe="future", baseline=0, observed=1)),
    ],
)
def test_causality_detects_prefix_and_future_dependencies(
    run: Callable[[Batch], array[int]], failure: CausalityFailure | None
) -> None:
    result = check_batch_causality(BATCH, size=len(BATCH), run=run, prefix=prefix, alter_future=altered, seed=9)
    assert result.positions == (0, 1, 2, 3)
    assert result.failure == failure


@pytest.mark.parametrize("result", [array("i", [0] * 4), array("b", [2] * 4), array("b", [0] * 3)])
def test_malformed_signal_is_rejected(result: array[int]) -> None:
    with pytest.raises(ValueError, match="signed-byte direction per bar"):
        check_batch_causality(BATCH, size=len(BATCH), run=lambda _: result, prefix=prefix, alter_future=altered, seed=9)


def test_long_runs_sample_reproducibly_and_include_boundaries() -> None:
    batch: Batch = (Decimal(1),) * 500

    def check(seed: int) -> CausalityReport:
        return check_batch_causality(
            batch,
            size=len(batch),
            run=causal,
            prefix=lambda stop: batch[:stop],
            alter_future=lambda stop: batch[:stop] + (Decimal(2),) * (len(batch) - stop),
            seed=seed,
        )

    first = check(17)
    assert first == check(17)
    assert first.positions != check(18).positions
    assert len(first.positions) == 64
    assert first.positions[0] == 0
    assert first.positions[-1] == len(batch) - 1
