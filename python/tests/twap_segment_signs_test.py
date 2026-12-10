from dataclasses import replace
from decimal import Decimal
from math import sqrt
from random import Random

import pytest
from glitch.models.twap_segment_signs import SegmentSignScenario, segment_sign_diagnostic

D = Decimal


def test_rejects_invalid_synthetic_inputs() -> None:
    for point, strike, volatility in (
        (D(0), D(100), D(1)),
        (D(100), D("NaN"), D(1)),
        (D(100), D(100), D(0)),
        (D("101.00000000000000000001"), D(100), D(1)),
    ):
        with pytest.raises(ValueError):
            segment_sign_diagnostic(SegmentSignScenario(point, strike, volatility))
    with pytest.raises(TypeError):
        replace(SegmentSignScenario(D(100), D(100), D(1)), extra=D(1))  # type: ignore[call-arg]


def test_all_declared_histories_reconcile_to_one_path_population() -> None:
    report = segment_sign_diagnostic(SegmentSignScenario(D(100), D(100), D(1)))
    assert report.label == "synthetic_segment_sign_diagnostic"
    assert report.paths == 32_768
    assert report.seed == 101
    rows = {row.history: row for row in report.rows}
    assert set(rows) == {(), (False,), (True,), (False, False), (False, True), (True, False), (True, True)}
    assert rows[()].matches == report.paths
    for prefix in ((), (False,), (True,)):
        parent, down, up = rows[prefix], rows[(*prefix, False)], rows[(*prefix, True)]
        assert parent.matches == down.matches + up.matches
        assert parent.target_ups == down.target_ups + up.target_ups
    for row in rows.values():
        assert row.probability == D(row.target_ups) / D(row.matches)


def test_empty_histories_remain_in_the_report() -> None:
    report = segment_sign_diagnostic(SegmentSignScenario(D(200), D(100), D("0.001")))
    empty = next(row for row in report.rows if row.history == (False,))
    assert empty.matches == empty.target_ups == 0
    assert empty.probability is None
    assert all(row.matches > 0 for row in report.rows if row.history[:1] == (True,))


def test_matches_independent_time_grid_simulation() -> None:
    scenario = SegmentSignScenario(D(103), D(100), D(1))
    report = segment_sign_diagnostic(scenario)
    rng = Random(202)
    counts = {row.history: [0, 0] for row in report.rows}
    for _ in range(12_000):
        point = 103.0
        averages = [100.0]
        for _ in range(3):
            point += rng.gauss(0, sqrt(240))
            total = 0.0
            for _ in range(12):
                next_point = point + rng.gauss(0, sqrt(5))
                total += (point + next_point) / 2
                point = next_point
            averages.append(total / 12)
        signs = (averages[1] >= averages[0], averages[2] >= averages[1])
        for length in range(3):
            bucket = counts[signs[:length]]
            bucket[0] += 1
            bucket[1] += averages[3] >= averages[0]
    for row in report.rows:
        matches, ups = counts[row.history]
        assert row.probability is not None
        assert abs(row.probability - D(ups) / D(matches)) < D("0.03")
