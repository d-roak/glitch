"""Shared, conservative admission control for read-only Hyperliquid requests."""

from __future__ import annotations

import fcntl
import json
import math
import os
import time
from collections.abc import Iterator
from contextlib import contextmanager
from contextvars import ContextVar
from dataclasses import dataclass
from datetime import UTC
from email.utils import parsedate_to_datetime
from pathlib import Path
from typing import TextIO, cast
from urllib.error import HTTPError

WINDOW_SECONDS = 60.0
WEIGHT_LIMIT = 240
MIN_SPACING_SECONDS = 0.1
MAX_RETRY_WAIT_SECONDS = 60.0
_CHEAP = frozenset(
    {"l2Book", "allMids", "clearinghouseState", "spotClearinghouseState", "orderStatus", "exchangeStatus"}
)
_STANDARD = frozenset(
    {"meta", "spotMeta", "metaAndAssetCtxs", "userAbstraction", "userFees", "frontendOpenOrders", "perpDexs"}
)
_HISTORY = frozenset({"fundingHistory", "userFunding", "userFillsByTime"})


class PublicRequestBudgetError(RuntimeError):
    """The caller's finite network-attempt allowance has been exhausted."""


@dataclass
class PublicRequestBudget:
    max_requests: int
    retry_429: bool = False
    requests: int = 0


_BUDGET: ContextVar[tuple[PublicRequestBudget, ...]] = ContextVar("public_info_budgets", default=())


@contextmanager
def public_request_budget(*, max_requests: int = 40, retry_429: bool = False) -> Iterator[PublicRequestBudget]:
    """Count every HTTP attempt, including retries, in this context and its parents."""
    if type(max_requests) is not int or not 1 <= max_requests <= 1000:
        raise ValueError("max_requests must be an integer from 1 to 1000")
    if type(retry_429) is not bool:
        raise ValueError("retry_429 must be boolean")
    budget = PublicRequestBudget(max_requests, retry_429)
    token = _BUDGET.set((*_BUDGET.get(), budget))
    try:
        yield budget
    finally:
        _BUDGET.reset(token)


def _state_path() -> Path:
    return Path.home() / ".cache" / "glitch" / "public-info-rate-limit.json"


def _weight(payload: dict[str, object]) -> int:
    kind = payload.get("type")
    if not isinstance(kind, str):
        raise ValueError("Public info requests require a supported type")
    if kind in _CHEAP:
        return 2
    if kind in _STANDARD:
        return 20
    if kind == "userRole":
        return 60
    if kind == "candleSnapshot":
        # Reserve the documented 5000-row maximum, regardless of requested range.
        return 104
    if kind in _HISTORY:
        # Includes the largest supported history response: 2000 fills / 20 + 20.
        return 120
    raise ValueError(f"Unsupported public info request type: {kind}")


def _number(value: object) -> float:
    if type(value) not in (int, float) or not math.isfinite(cast(float, value)) or cast(float, value) < 0:
        raise ValueError("Public pacing state requires finite nonnegative timestamps")
    return float(cast(float, value))


@contextmanager
def _locked_state() -> Iterator[tuple[TextIO, dict[str, object]]]:
    path = _state_path()
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    descriptor = os.open(path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    with os.fdopen(descriptor, "r+", encoding="utf-8") as stream:
        fcntl.flock(stream, fcntl.LOCK_EX)
        raw = stream.read()
        if not raw:
            state: dict[str, object] = {"events": [], "cooldown_until": 0.0, "last_time": 0.0}
        else:
            value: object = json.loads(raw)
            if not isinstance(value, dict) or set(value) != {"events", "cooldown_until", "last_time"}:
                raise ValueError("Invalid public pacing state; refusing requests")
            state = cast(dict[str, object], value)
        _number(state["cooldown_until"])
        _number(state["last_time"])
        events = state["events"]
        if not isinstance(events, list):
            raise ValueError("Invalid public pacing events; refusing requests")
        for event in events:
            if not isinstance(event, list) or len(event) != 2:
                raise ValueError("Invalid public pacing event; refusing requests")
            _number(event[0])
            if type(event[1]) is not int or not 1 <= event[1] <= WEIGHT_LIMIT:
                raise ValueError("Invalid public pacing weight; refusing requests")
        yield stream, state


def _save(stream: TextIO, state: dict[str, object]) -> None:
    stream.seek(0)
    json.dump(state, stream, separators=(",", ":"))
    stream.truncate()
    stream.flush()
    os.fsync(stream.fileno())


def admit_request(payload: dict[str, object]) -> None:
    """Reserve sliding-window weight across processes before each HTTP attempt."""
    weight = _weight(payload)
    budgets = _BUDGET.get()
    if any(budget.requests >= budget.max_requests for budget in budgets):
        raise PublicRequestBudgetError("Public request budget exhausted; resume from saved historical data")
    while True:
        with _locked_state() as (stream, state):
            now = time.time()
            if now < _number(state["last_time"]):
                raise ValueError("Wall clock moved backwards; public requests stopped")
            events = [event for event in cast(list[list[float]], state["events"]) if now - event[0] < WINDOW_SECONDS]
            wait = max(0.0, _number(state["cooldown_until"]) - now)
            if events:
                wait = max(wait, events[-1][0] + MIN_SPACING_SECONDS - now)
            remaining_weight = sum(event[1] for event in events) + weight
            for timestamp, old_weight in events:
                if remaining_weight <= WEIGHT_LIMIT:
                    break
                wait = max(wait, timestamp + WINDOW_SECONDS - now)
                remaining_weight -= old_weight
            state["last_time"] = now
            state["events"] = events
            if wait <= 0:
                events.append([now, weight])
                _save(stream, state)
                for budget in budgets:
                    budget.requests += 1
                return
            _save(stream, state)
        time.sleep(min(wait, MAX_RETRY_WAIT_SECONDS))


def _cooldown(delay: float) -> None:
    with _locked_state() as (stream, state):
        state["cooldown_until"] = max(_number(state["cooldown_until"]), time.time() + delay)
        _save(stream, state)


def _retry_after(value: str | None) -> float:
    if value is None:
        return 0.0
    try:
        seconds = float(value)
    except ValueError:
        try:
            when = parsedate_to_datetime(value)
            if when.tzinfo is None:
                when = when.replace(tzinfo=UTC)
            seconds = when.timestamp() - time.time()
        except (TypeError, ValueError, OverflowError) as cause:
            raise ValueError("Invalid Retry-After header; public requests stopped") from cause
    if not math.isfinite(seconds) or not math.isfinite(time.time() + seconds):
        raise ValueError("Retry-After must be finite; public requests stopped")
    return max(0.0, seconds)


def defer_after_429(error: HTTPError, *, attempt: int) -> bool:
    """Persist server cooldown even on the final failure; bound automatic retries."""
    try:
        delay = max(float((15, 30, 60)[attempt]), _retry_after(error.headers.get("Retry-After")))
    except ValueError as cause:
        _cooldown(60.0)
        raise error from cause
    _cooldown(delay)
    return attempt < 2 and delay <= MAX_RETRY_WAIT_SECONDS and all(budget.retry_429 for budget in _BUDGET.get())
