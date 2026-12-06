"""Offline regression for legacy journal admission after restart."""

import sqlite3
from contextlib import closing
from datetime import UTC, datetime
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=20, deadline=None)
@given(reason_suffix=st.integers(min_value=0, max_value=10_000), reopens=st.integers(min_value=1, max_value=4))
def test_persisted_halt_rejects_exposure_after_restart(reason_suffix: int, reopens: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        execution = import_module("quant.execution")
        risk = import_module("quant.risk")

    now = datetime(2026, 1, 1, tzinfo=UTC)
    address = "0x" + "0" * 40
    binding = SimpleNamespace(network="testnet", account_address=address)
    account = risk.Account(Decimal(100), {}, (), {}, Decimal(0), now)
    with TemporaryDirectory() as directory:
        path = Path(directory) / "journal.sqlite3"
        execution.OrderJournal(path, network="testnet", account_address=address).close()
        # Seed the same persisted halt on both revisions. The old writer had
        # no API for recording it, so neither branch calls that writer here.
        with closing(sqlite3.connect(path, autocommit=True)) as connection:
            connection.execute(
                "CREATE TABLE IF NOT EXISTS halt_events ("
                "id INTEGER PRIMARY KEY, event TEXT, recorded_at TEXT, reason TEXT)"
            )
            connection.execute(
                "INSERT INTO halt_events (event, recorded_at, reason) VALUES (?, ?, ?)",
                ("halt", now.isoformat(), f"offline stop {reason_suffix}"),
            )

        for _ in range(reopens):
            with closing(execution.OrderJournal(path, network="testnet", account_address=address)) as journal:
                with pytest.raises(execution.SubmissionError, match="halted"):
                    journal.assert_context(binding, account, reduce_only=False)
                journal.assert_context(binding, account, reduce_only=True)
