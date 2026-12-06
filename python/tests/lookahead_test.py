from collections.abc import Sequence

import pytest
from glitch.techniques.lookahead import assert_causal


def trailing(rows: Sequence[int]) -> list[int]:
    return [sum(rows[max(0, i - 1) : i + 1]) for i in range(len(rows))]


def centred(rows: Sequence[int]) -> list[int]:
    return [sum(rows[max(0, i - 1) : i + 2]) for i in range(len(rows))]


def test_perturbing_future_rows_leaves_trailing_output_unchanged() -> None:
    assert_causal(trailing, (1, 2, 3, 4), lambda value: value + 100)


def test_centred_filter_fails_at_first_affected_cutoff() -> None:
    with pytest.raises(AssertionError, match="cutoff 0"):
        assert_causal(centred, (1, 2, 3, 4), lambda value: value + 100)
