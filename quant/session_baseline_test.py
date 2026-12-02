import sqlite3
from datetime import UTC, datetime, timedelta, timezone
from decimal import Decimal
from pathlib import Path

import pytest

from quant.account import AccountSnapshotError
from quant.execution import OrderJournal
from quant.session_baseline import session_baseline

ADDRESS = "0x" + "1" * 40
FIRST = datetime(2026, 12, 2, 23, 58, tzinfo=UTC)


def test_opt_in_and_restart(tmp_path: Path) -> None:
    path = tmp_path / "daemon.sqlite3"
    journal = OrderJournal(path, network="testnet", account_address=ADDRESS, daemon=True)
    try:
        with pytest.raises(AccountSnapshotError, match="--session-baseline"):
            session_baseline(journal, Decimal("100.01"), at=FIRST, now=FIRST)
        assert not journal.daemon_events("hyperliquid")
        first = session_baseline(journal, Decimal("100.01"), at=FIRST, now=FIRST, allow_create=True)
        assert first.equity_change == Decimal(0)
    finally:
        journal.close()

    journal = OrderJournal(path, network="testnet", account_address=ADDRESS, daemon=True)
    try:
        later = (FIRST + timedelta(minutes=1)).astimezone(timezone(timedelta(hours=2)))
        result = session_baseline(journal, Decimal("99.98"), at=later, now=later, allow_create=True)
        assert result.first_seen_at == FIRST
        assert result.equity_change == Decimal("-0.03")
        assert journal.daily_baseline("hyperliquid", FIRST.date()) is None
        (event,) = journal.daemon_events("hyperliquid")
        assert event.kind == "session_baseline_established"
        assert event.details == {"day": "2026-12-02", "scope": "first_seen_session", "live_eligible": False}
    finally:
        journal.close()


def test_utc_rollover_and_out_of_order_observation(tmp_path: Path) -> None:
    journal = OrderJournal(tmp_path / "daemon.sqlite3", network="testnet", account_address=ADDRESS, daemon=True)
    try:
        session_baseline(journal, Decimal(100), at=FIRST, now=FIRST, allow_create=True)
        earlier = FIRST - timedelta(seconds=1)
        with pytest.raises(AccountSnapshotError, match="predates"):
            session_baseline(journal, Decimal(99), at=earlier, now=earlier, allow_create=True)
        midnight = FIRST + timedelta(minutes=2)
        with pytest.raises(AccountSnapshotError, match="UTC day"):
            session_baseline(journal, Decimal(99), at=FIRST, now=midnight, allow_create=True)
        with pytest.raises(AccountSnapshotError, match="--session-baseline"):
            session_baseline(journal, Decimal(99), at=midnight, now=midnight)
        result = session_baseline(journal, Decimal(99), at=midnight, now=midnight, allow_create=True)
        assert result.first_seen_at == midnight
        assert result.equity_change == Decimal(0)
        assert len(journal.daemon_events("hyperliquid")) == 2
    finally:
        journal.close()


def test_scope_event_failure_rolls_back_baseline(tmp_path: Path) -> None:
    path = tmp_path / "daemon.sqlite3"
    journal = OrderJournal(path, network="testnet", account_address=ADDRESS, daemon=True)
    try:
        with sqlite3.connect(path) as database:
            database.execute(
                "CREATE TRIGGER reject_event BEFORE INSERT ON daemon_events "
                "BEGIN SELECT RAISE(ABORT, 'scope event failed'); END"
            )
        with pytest.raises(sqlite3.IntegrityError, match="scope event failed"):
            session_baseline(journal, Decimal(100), at=FIRST, now=FIRST, allow_create=True)
        assert journal.default_venue_session(FIRST.date()) is None
        assert not journal.daemon_events("hyperliquid")
    finally:
        journal.close()
