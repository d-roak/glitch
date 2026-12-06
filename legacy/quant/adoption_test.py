from dataclasses import replace
from datetime import UTC, datetime, timedelta
from decimal import Decimal
from pathlib import Path

import pytest
from hyperliquid.utils.types import Cloid

from quant import execution
from quant.account import AccountSnapshot
from quant.account_test import baseline
from quant.execution import SubmissionError
from quant.execution_test import InfoStub, journal_at, order, risk_context


@pytest.mark.parametrize("difference", ["flat", "match", "orders", "positions", "both"])
def test_adoption_compares_persisted_exposure(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, difference: str) -> None:
    path = tmp_path / "journal.sqlite3"
    journal = journal_at(path)
    first, second = order(), order()
    orders = (first, second)
    position = {"BTC": Decimal("-0.02")}
    if difference != "flat":
        journal.record_expected_exposure(orders=orders, positions=position)
    journal.close()
    journal = journal_at(path)
    snapshots = 0

    def load(**kwargs: object) -> AccountSnapshot:
        nonlocal snapshots
        snapshots += 1
        snapshot = risk_context(datetime.now(UTC)).snapshot
        assert snapshot is not None
        actual_orders = tuple(reversed(orders)) if difference != "flat" else ()
        if difference in {"orders", "both"}:
            actual_orders = (first, replace(second, quantity=Decimal("0.005")))
        actual_positions = {} if difference in {"flat", "positions", "both"} else {"BTC": Decimal("-0.020")}
        return replace(
            snapshot, account=replace(snapshot.account, positions=actual_positions, open_orders=actual_orders)
        )

    monkeypatch.setattr(execution, "load_account_snapshot", load)
    result = execution.adopt_default_venue(InfoStub(first), journal, baseline=baseline)
    assert result.ready is (difference in {"flat", "match"})
    journal.close()
    journal = journal_at(path)
    if result.ready:
        assert execution.adopt_default_venue(InfoStub(first), journal, baseline=baseline).ready
        assert snapshots == 2
    else:
        assert result.halt_reason is not None
        assert execution.adopt_default_venue(InfoStub(first), journal, baseline=baseline) == result
        assert snapshots == 1
    journal.close()


@pytest.mark.parametrize("missing", [False, True])
def test_adoption_reconciles_every_intent_before_snapshot(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, missing: bool
) -> None:
    path = tmp_path / "journal.sqlite3"
    journal = journal_at(path)
    requests = [order(), order(), order()]
    started = datetime.now(UTC) - timedelta(seconds=1)
    for index, request in enumerate(requests):
        journal.record_intent(request, started + timedelta(milliseconds=index))
    journal.mark(requests[1].client_id, "accepted")
    journal.mark(requests[2].client_id, "unknown")
    journal.close()
    journal = journal_at(path)
    events = []

    class Info(InfoStub):
        def query_order_by_cloid(self, user: str, cloid: Cloid) -> object:
            events.append(cloid.to_raw())
            request = next(request for request in requests if request.client_id == cloid.to_raw())
            return InfoStub(request, missing=missing).query_order_by_cloid(user, cloid)

    def load(**kwargs: object) -> AccountSnapshot:
        events.append("snapshot")
        assert not journal.unresolved()
        snapshot = risk_context(datetime.now(UTC) + timedelta(milliseconds=1)).snapshot
        assert snapshot is not None
        return snapshot

    monkeypatch.setattr(execution, "load_account_snapshot", load)
    if missing:
        with pytest.raises(SubmissionError, match="do not resend"):
            execution.adopt_default_venue(Info(requests[0]), journal, baseline=baseline)
        assert events == [requests[0].client_id]
    else:
        assert execution.adopt_default_venue(Info(requests[0]), journal, baseline=baseline).ready
        assert events == [*(request.client_id for request in requests), "snapshot"]
    journal.close()


@pytest.mark.parametrize("difference", ["new order", "new position", "unidentified order"])
def test_adoption_checks_exposure_again_after_ready(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, difference: str
) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    unidentified = difference == "unidentified order"
    if unidentified:
        journal.record_expected_exposure(orders=(request,), positions={})
    changed = False

    def load(**kwargs: object) -> AccountSnapshot:
        snapshot = risk_context(datetime.now(UTC)).snapshot
        assert snapshot is not None
        orders = (request,) if unidentified or (changed and difference == "new order") else ()
        positions = {"BTC": Decimal("0.01")} if changed and difference == "new position" else {}
        return replace(
            snapshot,
            account=replace(snapshot.account, open_orders=orders, positions=positions),
            has_unidentified_orders=changed and unidentified,
        )

    monkeypatch.setattr(execution, "load_account_snapshot", load)
    assert execution.adopt_default_venue(InfoStub(request), journal, baseline=baseline).ready
    changed = True
    result = execution.adopt_default_venue(InfoStub(request), journal, baseline=baseline)
    assert not result.ready
    assert result.halt_reason is not None
    with pytest.raises(SubmissionError, match="adoption is halted"):
        journal.record_expected_exposure(orders=(), positions={})
    journal.close()
