from __future__ import annotations

import io
import json
import time
from collections.abc import Iterator
from datetime import UTC, datetime
from email.message import Message
from email.utils import format_datetime
from pathlib import Path
from urllib.error import HTTPError, URLError

import pytest

from quant import data, public_http
from quant.public_http import PublicRequestBudgetError, public_request_budget


@pytest.fixture
def clock(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> Iterator[list[float]]:
    now = [1000.0]

    def sleep(seconds: float) -> None:
        assert 0 < seconds <= 60
        now[0] += seconds

    monkeypatch.setattr(public_http, "_state_path", lambda: tmp_path / "pacing.json")
    monkeypatch.setattr(time, "time", lambda: now[0])
    monkeypatch.setattr(time, "sleep", sleep)
    yield now


def test_sliding_weight_limit_shared_between_budget_contexts(clock: list[float]) -> None:
    for _ in range(2):
        with public_request_budget(max_requests=1):
            public_http.admit_request({"type": "userFillsByTime"})
    with public_request_budget(max_requests=1):
        public_http.admit_request({"type": "userFillsByTime"})
    assert clock[0] == 1060


def test_account_read_sequence_can_fit_five_second_freshness_bound(clock: list[float]) -> None:
    for kind in (
        "userAbstraction",
        "clearinghouseState",
        "frontendOpenOrders",
        "allMids",
        "frontendOpenOrders",
        "clearinghouseState",
        "userAbstraction",
    ):
        public_http.admit_request({"type": kind})
    assert 1000.5 < clock[0] < 1001


def test_spot_metadata_uses_standard_weight(clock: list[float], tmp_path: Path) -> None:
    with public_request_budget(max_requests=1) as budget:
        public_http.admit_request({"type": "spotMeta"})
    state = json.loads((tmp_path / "pacing.json").read_text())
    assert (state["events"], budget.requests) == ([[1000.0, 20]], 1)


def test_nested_context_cannot_reset_parent_budget(clock: list[float]) -> None:
    with public_request_budget(max_requests=1) as outer:
        with public_request_budget(max_requests=2) as inner:
            public_http.admit_request({"type": "meta"})
            with pytest.raises(PublicRequestBudgetError, match="budget exhausted"):
                public_http.admit_request({"type": "meta"})
    assert (outer.requests, inner.requests) == (1, 1)


@pytest.mark.parametrize("limit", [True, 0, -1, 1001, 1.5])
def test_invalid_budget_rejected(limit: int) -> None:
    with pytest.raises(ValueError, match="max_requests"):
        with public_request_budget(max_requests=limit):
            pytest.fail("Invalid budget admitted")


@pytest.mark.parametrize("payload", [{}, {"type": "exchange"}, {"type": 1}])
def test_unknown_request_type_rejected(clock: list[float], payload: dict[str, object]) -> None:
    with pytest.raises(ValueError, match="[Tt]ype"):
        public_http.admit_request(payload)


def test_wall_clock_reversal_rejected(clock: list[float]) -> None:
    public_http.admit_request({"type": "meta"})
    clock[0] -= 1
    with pytest.raises(ValueError, match="clock moved backwards"):
        public_http.admit_request({"type": "meta"})


@pytest.mark.parametrize(
    "state", ["{}", '{"events":[],"cooldown_until":-1,"last_time":0}', '{"events":1,"cooldown_until":0,"last_time":0}']
)
def test_corrupt_state_stops_requests(clock: list[float], tmp_path: Path, state: str) -> None:
    (tmp_path / "pacing.json").write_text(state)
    with pytest.raises(ValueError):
        public_http.admit_request({"type": "meta"})


@pytest.mark.parametrize("as_date", [False, True])
def test_retry_after_is_honored_and_counted(clock: list[float], monkeypatch: pytest.MonkeyPatch, as_date: bool) -> None:
    calls: list[float] = []

    def open_request(*args: object, **kwargs: object) -> io.BytesIO:
        calls.append(clock[0])
        if len(calls) == 1:
            headers = Message()
            headers["Retry-After"] = (
                format_datetime(datetime.fromtimestamp(1045, UTC), usegmt=True) if as_date else "45"
            )
            raise HTTPError("https://api.hyperliquid.xyz/info", 429, "limited", headers, None)
        return io.BytesIO(b'{"ok":true}')

    monkeypatch.setattr(data, "urlopen", open_request)
    with public_request_budget(max_requests=2, retry_429=True) as budget:
        assert data._post("mainnet", {"type": "meta"}) == {"ok": True}
    assert calls == [1000, 1045]
    assert budget.requests == 2


def test_long_retry_after_stops_retry_and_persists_cooldown(
    clock: list[float], monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    calls: list[int] = []

    def limited(*args: object, **kwargs: object) -> io.BytesIO:
        calls.append(1)
        headers = Message()
        headers["Retry-After"] = "120"
        raise HTTPError("https://api.hyperliquid.xyz/info", 429, "limited", headers, None)

    monkeypatch.setattr(data, "urlopen", limited)
    with pytest.raises(HTTPError):
        data._post("mainnet", {"type": "meta"})
    assert len(calls) == 1
    assert json.loads((tmp_path / "pacing.json").read_text())["cooldown_until"] == 1120
    public_http.admit_request({"type": "meta"})
    assert clock[0] == 1120


def test_retry_cannot_exceed_network_budget(clock: list[float], monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[int] = []

    def limited(*args: object, **kwargs: object) -> io.BytesIO:
        calls.append(1)
        raise HTTPError("https://api.hyperliquid.xyz/info", 429, "limited", Message(), None)

    monkeypatch.setattr(data, "urlopen", limited)
    with public_request_budget(max_requests=1, retry_429=True), pytest.raises(PublicRequestBudgetError):
        data._post("mainnet", {"type": "meta"})
    assert calls == [1]


def test_budget_scope_stops_on_first_429_by_default(clock: list[float], monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[int] = []

    def limited(*args: object, **kwargs: object) -> io.BytesIO:
        calls.append(1)
        raise HTTPError("https://api.hyperliquid.xyz/info", 429, "limited", Message(), None)

    monkeypatch.setattr(data, "urlopen", limited)
    with public_request_budget(max_requests=40) as budget, pytest.raises(HTTPError):
        data._post("mainnet", {"type": "meta"})
    assert budget.requests == 1
    assert calls == [1]


@pytest.mark.parametrize("header", ["nan", "inf", "invalid date"])
def test_invalid_retry_header_still_raises_http_429_and_sets_cooldown(
    clock: list[float], monkeypatch: pytest.MonkeyPatch, tmp_path: Path, header: str
) -> None:
    def limited(*args: object, **kwargs: object) -> io.BytesIO:
        headers = Message()
        headers["Retry-After"] = header
        raise HTTPError("https://api.hyperliquid.xyz/info", 429, "limited", headers, None)

    monkeypatch.setattr(data, "urlopen", limited)
    with public_request_budget(max_requests=40) as budget, pytest.raises(HTTPError) as caught:
        data._post("mainnet", {"type": "meta"})
    assert caught.value.code == 429
    assert budget.requests == 1
    assert json.loads((tmp_path / "pacing.json").read_text())["cooldown_until"] == 1060


def test_transport_failures_are_not_retried(clock: list[float], monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[int] = []

    def unavailable(*args: object, **kwargs: object) -> io.BytesIO:
        calls.append(1)
        raise URLError("offline")

    monkeypatch.setattr(data, "urlopen", unavailable)
    with pytest.raises(URLError):
        data._post("mainnet", {"type": "meta"})
    assert calls == [1]


def test_successful_responses_are_never_cached(clock: list[float], monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[int] = []

    def response(*args: object, **kwargs: object) -> io.BytesIO:
        calls.append(1)
        return io.BytesIO(json.dumps({"sequence": len(calls)}).encode())

    monkeypatch.setattr(data, "urlopen", response)
    assert data._post("mainnet", {"type": "l2Book"}) == {"sequence": 1}
    assert data._post("mainnet", {"type": "l2Book"}) == {"sequence": 2}
