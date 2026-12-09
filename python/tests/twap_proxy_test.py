import json
from collections.abc import Iterator
from dataclasses import replace
from decimal import Decimal
from math import erfc, sqrt
from pathlib import Path

import pytest
from glitch.models.twap_proxy import ProxyDeclaration, replay_proxy
from glitch.models.twap_proxy_archive import archive_proxy_replay
from glitch.models.volatility import MINUTE_MS, Asset, Estimator, MinuteClose, Source

D = Decimal
CLOSE = 480
DECLARATION = ProxyDeclaration(Asset.BTC, Source.SYNTHETIC, CLOSE * MINUTE_MS, (CLOSE + 15) * MINUTE_MS, D("0.01"))


def closes(*, flat: bool = False) -> list[MinuteClose]:
    return [
        MinuteClose(minute * MINUTE_MS, D(100 if flat else 100 + minute % 13))
        for minute in range(CLOSE - 240, CLOSE + 16)
    ]


def test_replay_books_every_trial_and_scores_only_against_its_close() -> None:
    data = closes()
    result = replay_proxy(DECLARATION, data)
    assert result.evidence == "exploratory"
    assert result.declaration == DECLARATION
    assert len(result.rows) == 4
    first = result.rows[0]
    assert first.close_ms == CLOSE * MINUTE_MS
    assert first.as_of_ms == (CLOSE - 5) * MINUTE_MS
    assert first.estimator == Estimator.TRAILING
    assert [row.estimator for row in result.rows] == [Estimator.TRAILING, Estimator.EWMA] * 2
    assert first.maximum_ordering_gap == 0
    assert first.gap_exceeds_tolerance is False
    assert first.horizons[0].probability == D("0.5")  # The 5m opening close is the forecast point.
    returns = [data[i].price - data[i - 1].price for i in range(176, 236)]
    sigma = sqrt(float(sum(change**2 for change in returns) / 3600))
    displacement = data[235].price - first.horizons[1].strike_proxy
    expected = 0.5 * erfc(-float(displacement) / (sigma * sqrt(2 * 260)))
    assert float(first.horizons[1].probability or 0) == pytest.approx(expected)
    for contract in first.horizons:
        strike = data[CLOSE - contract.minutes - (CLOSE - 240)].price
        assert contract.strike_proxy == strike
        assert contract.up == (data[240].price >= strike)
        assert contract.probability is not None
        assert contract.brier == (contract.probability - int(contract.up)) ** 2

    changed = data[:]
    changed[240] = replace(data[240], price=D(1))
    revised = replay_proxy(DECLARATION, changed)
    assert revised.input_sha256 != result.input_sha256
    alternate = revised.rows[0]
    assert [item.probability for item in alternate.horizons] == [item.probability for item in first.horizons]
    assert alternate.horizons[0].up is False


def test_keeps_unavailable_rows_and_rejects_bad_declarations_and_data() -> None:
    report = replay_proxy(replace(DECLARATION, source=Source.HYPERLIQUID), closes(flat=True))
    assert report.declaration.source == Source.HYPERLIQUID
    assert len(report.rows) == 4
    for row in report.rows:
        assert row.error == "volatility unavailable"
        assert row.maximum_ordering_gap is None
        assert row.gap_exceeds_tolerance is None
        assert len(row.horizons) == 3
        assert all(item.probability is None and item.brier is None for item in row.horizons)

    with pytest.raises(ValueError, match="contiguous"):
        replay_proxy(DECLARATION, closes()[:40] + closes()[41:])
    with pytest.raises(ValueError, match="cover"):
        replay_proxy(DECLARATION, closes()[1:])
    with pytest.raises(ValueError, match="15-minute"):
        replay_proxy(replace(DECLARATION, first_close_ms=(CLOSE + 1) * MINUTE_MS), closes())
    with pytest.raises(ValueError, match="tolerance"):
        replay_proxy(replace(DECLARATION, gap_tolerance=D("1.1")), closes())


def test_archives_complete_report_and_rejects_reuse(tmp_path: Path) -> None:
    run = tmp_path / "run"
    report = archive_proxy_replay(run, DECLARATION, closes())
    declaration = json.loads((run / "declaration.json").read_text())
    assert declaration["gap_tolerance"] == "0.01"
    assert declaration["variants"] == [row.estimator.value for row in report.rows[:2]]

    original = (run / "result.json").read_bytes()
    result = json.loads(original)
    assert result["status"] == "completed"
    archived = result["report"]
    assert archived["declaration"] == declaration
    assert archived["input_sha256"] == report.input_sha256
    assert len(archived["rows"]) == 4
    first = archived["rows"][0]["horizons"][0]
    assert first["probability"] == "0.5"
    assert first["brier"] == "0.25"

    with pytest.raises(FileExistsError):
        archive_proxy_replay(run, DECLARATION, closes(flat=True))
    assert (run / "result.json").read_bytes() == original


def test_retains_unavailable_cells_and_rejected_attempts(tmp_path: Path) -> None:
    flat = tmp_path / "flat"
    archive_proxy_replay(flat, DECLARATION, closes(flat=True))
    rows = json.loads((flat / "result.json").read_text())["report"]["rows"]
    assert len(rows) == 4
    assert all(row["error"] == "volatility unavailable" for row in rows)
    assert all(row["horizons"][0]["brier"] is None for row in rows)

    rejected = tmp_path / "rejected"
    with pytest.raises(ValueError, match="cover"):
        archive_proxy_replay(rejected, DECLARATION, closes()[1:])
    assert (rejected / "declaration.json").is_file()
    result = json.loads((rejected / "result.json").read_text())
    assert result["status"] == "rejected"
    assert "cover" in result["error"]
    with pytest.raises(FileExistsError):
        archive_proxy_replay(rejected, DECLARATION, closes())


def test_interrupted_attempt_leaves_only_predeclared_inputs(tmp_path: Path) -> None:
    run = tmp_path / "interrupted"

    class InterruptedCloses(list[MinuteClose]):
        def __iter__(self) -> Iterator[MinuteClose]:
            assert (run / "declaration.json").exists()
            assert not (run / "result.json").exists()
            raise KeyboardInterrupt

    with pytest.raises(KeyboardInterrupt):
        archive_proxy_replay(run, DECLARATION, InterruptedCloses())
    assert sorted(item.name for item in run.iterdir()) == ["declaration.json"]
