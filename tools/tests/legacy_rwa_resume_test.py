"""Regression coverage for rejecting modified cached RWA screen reports."""

import json
from dataclasses import replace
from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Never

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=16, deadline=None)
@given(
    mutation=st.one_of(
        st.just(("live_eligible", True)),
        st.tuples(st.just("slippage_bps_per_fill"), st.integers(min_value=3, max_value=25).map(str)),
    )
)
def test_resume_preserves_files_when_cached_report_differs(mutation: tuple[str, bool | str]) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        screen = import_module("quant.screen")
        fixtures = import_module("quant.experiment_test")

    def synthetic_dataset(*, network: str, coin: str, interval: str, start_ms: int, end_ms: int) -> object:
        sample = fixtures.dataset()
        return replace(
            sample,
            network=network,
            coin=coin,
            interval=interval,
            start_ms=start_ms,
            end_ms=end_ms,
            fetched_at_ms=end_ms + 1,
            candles=tuple(
                replace(bar, start_ms=bar.start_ms + start_ms, end_ms=bar.end_ms + start_ms) for bar in sample.candles
            ),
            funding=tuple(replace(event, time_ms=event.time_ms + start_ms) for event in sample.funding),
        )

    def deny_network(*args: object, **kwargs: object) -> Never:
        raise AssertionError("The cached RWA screen requested network data")

    with TemporaryDirectory() as directory, pytest.MonkeyPatch.context() as patch:
        root = Path(directory) / "screen"
        patch.setattr(
            screen,
            "_post",
            lambda *args: {"collateralToken": 0, "universe": [{"name": "xyz:GOLD", "szDecimals": 3}]},
        )
        patch.setattr(screen, "fetch_dataset", synthetic_dataset)
        screen.screen_rwa(root, hours=600)
        patch.setattr(screen, "_post", deny_network)
        patch.setattr(screen, "fetch_dataset", deny_network)

        path = root / "xyz-GOLD-report.json"
        report = json.loads(path.read_text(encoding="utf-8"))
        key, value = mutation
        report[key] = value
        path.write_text(json.dumps(report), encoding="utf-8")
        before = {item.name: item.read_bytes() for item in root.iterdir()}

        with pytest.raises(ValueError, match="Saved report differs"):
            screen.screen_rwa(root, hours=600, resume=True)
        assert before == {item.name: item.read_bytes() for item in root.iterdir()}
