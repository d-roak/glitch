"""Read-only BTC entry preflight for a dedicated Hyperliquid testnet account."""

from collections.abc import Callable
from dataclasses import dataclass
from datetime import UTC, datetime
from decimal import Decimal
from typing import Literal, NoReturn

from quant.account import AccountSnapshot, DailyBaseline, load_account_snapshot
from quant.execution import OrderJournal, SubmissionError


@dataclass(frozen=True)
class BtcEntryBudget:
    """Maximum gross entry notional at the snapshot, in USD."""

    snapshot: AccountSnapshot
    maximum_notional: Decimal
    coin: Literal["BTC"] = "BTC"


def _halt(journal: OrderJournal, reason: str) -> NoReturn:
    journal.halt_btc(reason)
    raise SubmissionError(f"BTC entry guard halted: {reason}") from None


def btc_entry_budget(journal: OrderJournal, *, baseline: Callable[[datetime], DailyBaseline]) -> BtcEntryBudget:
    """Read fresh account evidence and compute a flat-account entry ceiling."""
    if journal.network != "testnet":
        raise SubmissionError("BTC entry guard requires testnet")
    latched = journal.btc_halt_reason()
    if latched is not None:
        raise SubmissionError(f"BTC entry guard already halted: {latched}")
    if journal.unresolved():
        _halt(journal, "unresolved order intent")
    try:
        snapshot = load_account_snapshot(
            network=journal.network, account_address=journal.account_address, baseline=baseline
        )
        snapshot.check(network=journal.network, address=journal.account_address, now=datetime.now(UTC), maximum_age=5)
        journal.assert_snapshot_after_reconciliation(snapshot)
    except Exception:
        _halt(journal, "missing, stale, or inconsistent account evidence")

    account = snapshot.account
    if account.positions or account.open_orders or account.halted:
        _halt(journal, "expected a flat dedicated account with no open orders")
    opening_equity = snapshot.opening_equity
    withdrawable = snapshot.withdrawable
    if opening_equity is None or opening_equity <= 0 or withdrawable is None:
        _halt(journal, "missing positive opening equity or collateral evidence")
    if account.daily_pnl <= -opening_equity * Decimal("0.05"):
        _halt(journal, "UTC-day loss reached 5% of opening equity")
    return BtcEntryBudget(snapshot, min(withdrawable, account.equity) * Decimal("0.10"))
