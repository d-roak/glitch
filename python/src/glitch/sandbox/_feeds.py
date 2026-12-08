"""Trusted subprocess entry point for the feeds backtest worker."""

import json
import os
import sys
from decimal import Decimal
from hashlib import sha256
from pathlib import Path
from statistics import mean, stdev
from threading import Event, Thread
from typing import Any

from . import HOUR_MS, Bar, Funding, SandboxError, backtest

MAX_ARCHIVE_BYTES = 16 * 1024 * 1024
MAX_RESULT_BYTES = 512 * 1024


def _load(root: Path, archive: dict[str, Any], start: int, end: int) -> tuple[list[Bar], list[Funding]]:
    root = root.resolve(strict=True)
    path = (root / archive["path"]).resolve(strict=True)
    if not path.is_relative_to(root) or not path.is_file():
        raise SandboxError("Hourly archive must be a regular file inside the archive root")
    with path.open("rb") as stream:
        raw = stream.read(MAX_ARCHIVE_BYTES + 1)
    if len(raw) > MAX_ARCHIVE_BYTES:
        raise SandboxError("Hourly archive exceeds the input size limit")
    dataset = json.loads(raw)
    mock = archive["mock"]
    if (mock and dataset.get("mock") is not True) or (not mock and "mock" in dataset):
        raise SandboxError("Hourly archive mock marker does not match the selected mode")
    network, source = (
        ("mock", "glitch-feeds/mock-backtest-v1") if mock else ("mainnet", "https://api.hyperliquid.xyz/info")
    )
    if (
        dataset["schema_version"] != 1
        or dataset["network"] != network
        or dataset["source"] != source
        or dataset["interval"] != "1h"
        or dataset["coin"] != archive["instrument"]
    ):
        raise SandboxError("Hourly archive identity mismatch")
    bars: list[Bar] = []
    expected = start
    for row in dataset["candles"]:
        t = row["start_ms"]
        if start <= t < end:
            if type(t) is not int or t != expected or row["end_ms"] != t + HOUR_MS:
                raise SandboxError("Hourly archive has a gap, duplicate or invalid candle bounds")
            prices = (row["open"], row["high"], row["low"], row["close"])
            if any(not isinstance(price, str) or len(price) > 80 for price in prices):
                raise SandboxError("Hourly archive has invalid decimal prices")
            bars.append((t, *prices))
            expected += HOUR_MS
    if expected != end or len(bars) < 2:
        raise SandboxError("Hourly archive does not cover the requested range of at least two hours")
    funding: list[Funding] = []
    for row in dataset["funding"]:
        t = row["time_ms"]
        if start <= t < end:
            rate = row["rate"]
            if type(t) is not int or not isinstance(rate, str) or len(rate) > 80:
                raise SandboxError("Hourly archive has invalid funding")
            funding.append((t, rate))
    if [t // HOUR_MS for t, _ in funding] != list(range(start // HOUR_MS, end // HOUR_MS)):
        raise SandboxError("Hourly archive requires one funding observation per requested hour")
    return bars, funding


def _metrics(bars: list[Bar], replay: dict[str, Any]) -> dict[str, Any]:
    times = [bars[0][0], *(bar[0] + HOUR_MS for bar in bars)]
    balances = [Decimal(value) for value in replay["equity"]]
    peak = balances[0]
    drawdown = []
    for t, balance in zip(times, balances, strict=True):
        peak = max(peak, balance)
        drawdown.append({"t": t, "v": float(balance / peak - 1)})
    returns = [float(b / a - 1) for a, b in zip(balances, balances[1:], strict=False)]
    deviation = stdev(returns)
    stats = replay["statistics"]
    return {
        "summary": {
            "net_return": float(Decimal(stats["return_pct"]) / 100),
            "max_drawdown": float(Decimal(stats["drawdown_pct"]) / 100),
            "trades": stats["trades"],
            "sharpe": mean(returns) / deviation if deviation else None,
        },
        "equity": [{"t": t, "v": float(balance)} for t, balance in zip(times, balances, strict=True)],
        "drawdown": drawdown,
        "fills": replay["fills"],
        "closed_pnl": [float(Decimal(value)) for value in stats["closed_pnl"]],
    }


def _watch_lease(cancel: Event) -> None:
    os.read(0, 1)
    cancel.set()


def _main(path: Path) -> None:
    cancel = Event()
    Thread(target=_watch_lease, args=(cancel,), daemon=True).start()
    digest = None
    report: dict[str, Any]
    try:
        job = json.loads(path.read_bytes())
        request = job["request"]
        bars: list[Bar]
        funding: list[Funding]
        if job.get("mock_bars") is not None and job["archive"]["mock"] is True:
            bars = [(t, open_, high, low, close) for t, open_, high, low, close in job["mock_bars"]]
            # The dashboard's mock candle replay assumes zero funding.
            funding = [(bar[0], "0") for bar in bars]
        else:
            bars, funding = _load(Path(job["root"]), job["archive"], request["start"], request["end"])
        digest = sha256(json.dumps([bars, funding], separators=(",", ":")).encode("ascii")).hexdigest()
        payload = backtest(
            job["source"],
            bars,
            funding,
            request["params"],
            cancel=cancel,
            initial_cash="10000",
            exposure="0.25",
            min_notional="10",
            size_decimals=5,
            fee_bps=format(Decimal(job["fee_bps"]), "f"),
            slippage_bps="0",
            credit_funding=True,
        )
        result = _metrics(bars, json.loads(payload))
        if len(json.dumps(result, separators=(",", ":"), allow_nan=False)) > MAX_RESULT_BYTES:
            raise SandboxError("Native replay result exceeds the trial storage limit")
        report = {"data_sha256": digest, "result": result}
    except SandboxError as error:
        report = {"data_sha256": digest, "error": str(error)}
    except Exception:
        # Do not expose host paths or native exception details in the dashboard.
        message = "Native hourly replay or result processing failed" if digest else "Hourly archive missing or invalid"
        report = {"data_sha256": digest, "error": message}
    print(json.dumps(report, separators=(",", ":"), allow_nan=False), flush=True)


if __name__ == "__main__":
    _main(Path(sys.argv[1]))
