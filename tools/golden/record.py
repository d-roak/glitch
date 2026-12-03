"""Record calls made by the fixed offline pytest cases and generated boundaries."""

from __future__ import annotations

import inspect
import json
import math
from collections.abc import Callable, Iterator
from dataclasses import replace
from datetime import timedelta
from decimal import Context, Decimal, localcontext
from functools import wraps
from importlib import import_module

import pytest

from tools.golden.export import ROOT, canonical

FUNCTIONS = {
    "data": ("validate_dataset",),
    "paper": ("simulate",),
    "polymarket": ("fee_for", "estimate_buy", "complete_set", "incremental_entry"),
    "risk": ("check_order",),
    "statistics": ("trade_statistics",),
    "tick_schema": ("parse_message",),
}
SOURCE_MODULES = {
    "data": ("data", "public_http"),
    "paper": ("paper", "data", "public_http"),
    "polymarket": ("polymarket",),
    "risk": ("risk",),
    "statistics": ("statistics", "paper", "data", "public_http"),
    "tick_schema": ("tick_schema", "data", "public_http"),
}
DATA_TESTS = (
    "test_roundtrip_preserves_exact_decimals_and_provenance",
    "test_rejects_invalid_window",
    "test_rejects_more_than_5000_candles",
    "test_rejects_bad_candles",
    "test_rejects_bad_funding",
    "test_rejects_malformed_local_schema",
)


def json_inputs(value: object) -> object:
    if isinstance(value, float) and not math.isfinite(value):
        return {"nonfinite_float": str(value)}
    if isinstance(value, dict):
        return {key: json_inputs(item) for key, item in value.items()}
    if isinstance(value, (tuple, list)):
        return [json_inputs(item) for item in value]
    return value


class Recorder:
    def __init__(self, module: str) -> None:
        self.module = module
        self.cases: list[dict[str, object]] = []
        self.origin = ""
        self.ordinal = 0

    def wrap(self, function: Callable[..., object]) -> Callable[..., object]:
        signature = inspect.signature(function)
        qualified = f"{function.__module__}.{function.__qualname__}"

        @wraps(function)
        def record(*args: object, **kwargs: object) -> object:
            bound = signature.bind(*args, **kwargs)
            bound.apply_defaults()
            self.ordinal += 1
            try:
                inputs = json.loads(canonical(json_inputs(bound.arguments)))
            except ValueError as exc:
                raise TypeError(f"Unable to encode inputs to {qualified}") from exc
            case = {
                "origin": self.origin,
                "call": self.ordinal,
                "function": qualified,
                "inputs": inputs,
            }
            try:
                result = function(*args, **kwargs)
            except ValueError as exc:
                case["rejection"] = {"code": type(exc).__name__, "message": str(exc)}
                raise
            else:
                try:
                    case["expected"] = json.loads(canonical(result))
                except ValueError as exc:
                    raise TypeError(f"Unable to encode output from {qualified}") from exc
                return result
            finally:
                self.cases.append(case)

        return record

    @pytest.hookimpl(wrapper=True)
    def pytest_runtest_call(self, item: pytest.Item) -> Iterator[None]:
        self.origin = item.nodeid
        self.ordinal = 0
        target = import_module(f"quant.{self.module}")
        tests = import_module(f"quant.{self.module}_test")
        with pytest.MonkeyPatch.context() as patch:
            for name in FUNCTIONS[self.module]:
                function = getattr(target, name)
                wrapped = self.wrap(function)
                patch.setattr(target, name, wrapped)
                if getattr(tests, name, None) is function:
                    patch.setattr(tests, name, wrapped)
            if self.module == "risk":
                patch.setattr(target.Position, "apply_fill", self.wrap(target.Position.apply_fill))
            yield

    def boundary(self, name: str, function: Callable[..., object], *args: object, **kwargs: object) -> None:
        self.origin = f"edge/{name}"
        self.ordinal = 0
        try:
            self.wrap(function)(*args, **kwargs)
        except ValueError as exc:
            if "rejection" not in self.cases[-1]:
                raise RuntimeError(f"Unable to encode {name}") from exc


def boundaries(recorder: Recorder) -> None:
    if recorder.module == "polymarket":
        from quant.polymarket import estimate_buy, fee_for
        from quant.polymarket_test import NOW, book, market

        instrument = market()
        for price in ("0.123456789012345678901234", "0.1234567890123456789012345", "0", "-0.01"):
            recorder.boundary(f"fee-price/{price}", fee_for, instrument, Decimal(5), Decimal(price))
        for age in (1999, 2000, 2001):
            recorder.boundary(
                f"book-age/{age}", estimate_buy, instrument, book(instrument, now_ms=NOW - age), Decimal(5), now_ms=NOW
            )
    elif recorder.module == "risk":
        from quant.risk import check_order
        from quant.risk_test import ACCOUNT, INSTRUMENT, LIMITS, ORDER, QUOTE
        from quant.risk_test import NOW as RISK_NOW

        for age in (9, 10, 11):
            quote = replace(QUOTE, observed_at=RISK_NOW - timedelta(seconds=age))
            recorder.boundary(f"quote-age/{age}", check_order, ORDER, INSTRUMENT, quote, ACCOUNT, LIMITS, now=RISK_NOW)
    elif recorder.module == "paper":
        from quant.data import Funding
        from quant.paper import simulate
        from quant.paper_test import HOUR, bars

        for jitter in (0, 1, 999):
            events = tuple(Funding(i * HOUR + jitter, Decimal(".001"), Decimal(0)) for i in range(5))
            recorder.boundary(
                f"funding-jitter/{jitter}",
                simulate,
                bars(["100", "100", "110", "90", "100"]),
                events,
                [1, -1, -1, 0, 0],
                sz_decimals=3,
                fee_bps=Decimal(9),
                slippage_bps=Decimal(2),
            )


def vectors(module: str) -> object:
    recorder = Recorder(module)
    path = f"quant/{module}_test.py"
    tests = [f"{path}::{name}" for name in DATA_TESTS] if module == "data" else [path]
    if module == "tick_schema":
        tests.extend(["-k", "not test_rejects_oversized_utf8_frame and not test_rejects_unbounded_trade_count"])
    with localcontext(Context(prec=28)):
        status = pytest.main(["--rootdir", str(ROOT), "-q", "-p", "no:cacheprovider", *tests], plugins=[recorder])
        if status != pytest.ExitCode.OK or not recorder.cases:
            raise RuntimeError(f"Could not record passing {module} cases (pytest exit code {status})")
        boundaries(recorder)
    return {
        "schema_version": 1,
        "decimal_context": {"precision": 28, "rounding": "ROUND_HALF_EVEN"},
        "cases": sorted(recorder.cases, key=lambda case: (str(case["origin"]), int(str(case["call"])))),
    }
