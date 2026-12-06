"""Replay the durable journal admission regression from issue #41 and PR #55."""

import sqlite3
from contextlib import closing
from datetime import UTC, datetime, timedelta
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"
HALTED_AT = datetime(2026, 1, 1, tzinfo=UTC)


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(
    network=st.sampled_from(("testnet", "mainnet")),
    address_bytes=st.binary(min_size=20, max_size=20),
    reason=st.text(alphabet=st.characters(categories=("L", "N")), min_size=1, max_size=48),
    snapshot_delay=st.integers(min_value=1, max_value=3600),
)
def test_persisted_halt_blocks_exposure_after_reopen(
    network: str, address_bytes: bytes, reason: str, snapshot_delay: int
) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        execution = import_module("quant.execution")
        risk = import_module("quant.risk")

    address = f"0x{address_bytes.hex()}"
    binding = SimpleNamespace(network=network, account_address=address)
    account = risk.Account(
        equity=Decimal(1000),
        positions={},
        open_orders=(),
        marks={},
        daily_pnl=Decimal(0),
        observed_at=HALTED_AT + timedelta(seconds=snapshot_delay),
    )
    with TemporaryDirectory() as directory:
        path = Path(directory) / "journal.sqlite"
        with closing(execution.OrderJournal(path, network=network, account_address=address)) as journal:
            journal.assert_context(binding, account, reduce_only=False)

        # Seed the same persisted state on both revisions. The parent of #55 has
        # neither the halt table nor a halt writer.
        with closing(sqlite3.connect(path)) as connection, connection:
            connection.execute("""CREATE TABLE IF NOT EXISTS halt_events (
                id INTEGER PRIMARY KEY,
                event TEXT NOT NULL CHECK(event IN ('halt', 'release')),
                recorded_at TEXT NOT NULL,
                reason TEXT,
                CHECK((event='halt' AND reason IS NOT NULL AND length(trim(reason)) > 0)
                      OR (event='release' AND reason IS NULL)))""")
            connection.execute(
                "INSERT INTO halt_events(event, recorded_at, reason) VALUES ('halt', ?, ?)",
                (HALTED_AT.isoformat(), reason),
            )

        with closing(execution.OrderJournal(path, network=network, account_address=address)) as journal:
            journal.assert_context(binding, account, reduce_only=True)
            with pytest.raises(execution.SubmissionError, match="Order journal is halted"):
                journal.assert_context(binding, account, reduce_only=False)
