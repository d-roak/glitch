"""First-seen equity for read-only native Hyperliquid diagnostics."""

from dataclasses import dataclass
from datetime import UTC, datetime
from decimal import Decimal

from quant.account import AccountSnapshotError
from quant.execution import OrderJournal


@dataclass(frozen=True)
class SessionBaseline:
    first_seen_at: datetime
    first_seen_equity: Decimal
    equity_change: Decimal


def session_baseline(
    journal: OrderJournal, equity: Decimal, *, at: datetime, now: datetime, allow_create: bool = False
) -> SessionBaseline:
    if at.utcoffset() is None or now.utcoffset() is None:
        raise AccountSnapshotError("Session baseline requires timezone-aware timestamps")
    at = at.astimezone(UTC)
    day = at.date()
    if day != now.astimezone(UTC).date():
        raise AccountSnapshotError("Session baseline requires an observation from the current UTC day")
    if not equity.is_finite() or equity < 0:
        raise AccountSnapshotError("Session baseline requires finite nonnegative equity")
    stored = journal.default_venue_session(day)
    if stored is None:
        if not allow_create:
            raise AccountSnapshotError("No baseline for this UTC day; use --session-baseline to establish one")
        journal.record_default_venue_session(first_seen_at=at, equity=equity)
        stored = (equity, at)
    first_equity, first_seen_at = stored
    if first_seen_at.utcoffset() is None or first_seen_at.astimezone(UTC).date() != day:
        raise AccountSnapshotError("Stored session baseline must cover the current UTC day")
    if not first_equity.is_finite() or first_equity < 0:
        raise AccountSnapshotError("Invalid stored session equity")
    if at < first_seen_at:
        raise AccountSnapshotError("Equity observation predates the session baseline")
    return SessionBaseline(first_seen_at, first_equity, equity - first_equity)
