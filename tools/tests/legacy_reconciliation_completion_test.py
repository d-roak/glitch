"""A reconciliation marker must include the time spent waiting for evidence."""

import sqlite3
from contextlib import closing
from datetime import UTC, datetime, timedelta, tzinfo
from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Self

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(elapsed_ms=st.integers(-1000, 1000))
@example(elapsed_ms=1)
def test_reconciliation_marker_uses_completion_time(elapsed_ms: int) -> None:
    started = datetime(2026, 1, 1, tzinfo=UTC)
    completed = started + timedelta(milliseconds=elapsed_ms)

    class Clock(datetime):
        @classmethod
        def now(cls, tz: tzinfo | None = None) -> Self:
            current = completed.replace(tzinfo=None) if tz is None else completed.astimezone(tz)
            return cls.combine(current.date(), current.timetz())

    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        execution = import_module("quant.execution")
        fixtures = import_module("quant.execution_test")
        patch.setattr(execution, "datetime", Clock)

        with TemporaryDirectory() as working_dir:
            path = Path(working_dir) / "journal.sqlite3"
            request = fixtures.order()
            with closing(fixtures.journal_at(path)) as journal:
                journal.record_intent(request, started - timedelta(seconds=2))
                assert journal.reconcile(fixtures.InfoStub(request), request.client_id, now=started) == "filled"
            with closing(sqlite3.connect(path)) as database:
                row = database.execute("SELECT reconciled_at FROM binding WHERE id=1").fetchone()
            assert row == (max(started, completed).isoformat(),)
