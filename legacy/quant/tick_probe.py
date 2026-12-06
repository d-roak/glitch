"""Frozen delayed top-of-book imbalance diagnostic; never an execution model."""

from __future__ import annotations

import hashlib
from dataclasses import dataclass, field
from decimal import Decimal
from pathlib import Path
from typing import cast

from quant.tick_quality import iter_tick_records, summarize_ticks

COINS = ("BTC", "ETH", "SOL", "HYPE", "xyz:GOLD", "xyz:CL", "xyz:XYZ100", "xyz:NVDA")
THRESHOLD = Decimal("0.6")
DELAY_MS = 1000
HOLD_MS = 30_000
MAX_AGE_MS = 2000
BIN_MS = 600_000
SOURCE = "https://arxiv.org/abs/1512.03492"
CODE_FILES = ("tick_probe.py", "tick_quality.py", "tick_schema.py", "data.py")


@dataclass(frozen=True)
class _Quote:
    received: int
    source: int
    bid: Decimal
    ask: Decimal
    bid_size: Decimal
    ask_size: Decimal


@dataclass(frozen=True)
class _Pending:
    signal: _Quote
    side: int


@dataclass(frozen=True)
class _Active:
    signal: _Quote
    side: int
    entry: _Quote


@dataclass
class _Market:
    last: _Quote | None = None
    position: _Pending | _Active | None = None
    signals: int = 0
    entries: int = 0
    censored_pending: int = 0
    censored_active: int = 0
    valid_quotes: int = 0
    exclusions: dict[str, int] = field(default_factory=dict)
    cancellations: dict[str, int] = field(default_factory=dict)
    observations: list[dict[str, object]] = field(default_factory=list)

    def cancel(self, reason: str) -> None:
        if self.position is not None:
            self.censored_pending += int(isinstance(self.position, _Pending))
            self.censored_active += int(isinstance(self.position, _Active))
            self.cancellations[reason] = self.cancellations.get(reason, 0) + 1
            self.position = None

    def exclude(self, reason: str) -> None:
        self.exclusions[reason] = self.exclusions.get(reason, 0) + 1
        self.cancel(reason)
        self.last = None


def _quote(body: dict[str, object], received: int) -> _Quote | str:
    source = cast(int, body["time"])
    if source > received:
        return "future_source"
    if received - source > MAX_AGE_MS:
        return "stale_source"
    levels = cast(list[list[dict[str, object]]], body["levels"])
    if not all(levels):
        return "empty_quote"
    bid, ask = levels[0][0], levels[1][0]
    quote = _Quote(
        received,
        source,
        Decimal(cast(str, bid["px"])),
        Decimal(cast(str, ask["px"])),
        Decimal(cast(str, bid["sz"])),
        Decimal(cast(str, ask["sz"])),
    )
    if quote.bid >= quote.ask:
        return "locked_or_crossed_quote"
    return quote


def _outcome(position: _Active, exit_quote: _Quote, declared_at: int) -> dict[str, object]:
    long = position.side == 1
    entry = position.entry
    entry_price = entry.ask if long else entry.bid
    exit_price = exit_quote.bid if long else exit_quote.ask
    entry_size = entry.ask_size if long else entry.bid_size
    exit_size = exit_quote.bid_size if long else exit_quote.ask_size
    gross = position.side * (exit_price - entry_price) / entry_price * 10_000
    return {
        "side": "long" if long else "short",
        "signal_ms": position.signal.received,
        "entry_ms": entry.received,
        "exit_ms": exit_quote.received,
        "entry_source_ms": entry.source,
        "exit_source_ms": exit_quote.source,
        "bin": (position.signal.received - declared_at) // BIN_MS,
        "entry_lateness_ms": entry.received - position.signal.received - DELAY_MS,
        "exit_lateness_ms": exit_quote.received - entry.received - HOLD_MS,
        "entry_price": str(entry_price),
        "exit_price": str(exit_price),
        "entry_top_size": str(entry_size),
        "exit_top_size": str(exit_size),
        "entry_top_notional": str(entry_size * entry_price),
        "exit_top_notional": str(exit_size * exit_price),
        "gross_bps": str(gross),
        "net_9bps": str(gross - 9),
        "net_18bps": str(gross - 18),
    }


def _advance(market: _Market, quote: _Quote, declared_at: int) -> None:
    previous = market.last
    market.last = quote
    if previous is not None and (quote.source < previous.source or quote.received < previous.received):
        market.exclude("timestamp_regression")
        return
    market.valid_quotes += 1
    if previous is not None and (
        quote.source - previous.source > MAX_AGE_MS or quote.received - previous.received > MAX_AGE_MS
    ):
        market.cancel("quote_gap")
        return
    position = market.position
    if isinstance(position, _Pending):
        due = position.signal.received + DELAY_MS
        if quote.received > due + MAX_AGE_MS:
            market.cancel("late_entry")
        elif quote.received >= due:
            market.position = _Active(position.signal, position.side, quote)
            market.entries += 1
        return
    if isinstance(position, _Active):
        due = position.entry.received + HOLD_MS
        if quote.received > due + MAX_AGE_MS:
            market.cancel("late_exit")
        elif quote.received >= due:
            market.observations.append(_outcome(position, quote, declared_at))
            market.position = None
        # An exit quote cannot also create another observation.
        return
    imbalance = (quote.bid_size - quote.ask_size) / (quote.bid_size + quote.ask_size)
    if abs(imbalance) >= THRESHOLD:
        market.position = _Pending(quote, 1 if imbalance > 0 else -1)
        market.signals += 1


def _metrics(observations: list[dict[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {"completed": len(observations)}
    for key in ("gross_bps", "net_9bps", "net_18bps"):
        values = [Decimal(cast(str, observation[key])) for observation in observations]
        positives = sum(value > 0 for value in values)
        result[f"mean_{key}"] = str(sum(values, Decimal(0)) / len(values)) if values else None
        result[f"positive_{key}"] = positives
        result[f"positive_fraction_{key}"] = str(Decimal(positives) / len(values)) if values else None
    return result


def _hashes() -> dict[str, str]:
    return {name: hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest() for name in CODE_FILES}


def evaluate_ticks(capture: Path) -> dict[str, object]:
    """Stream integrity-checked saved quotes under the fixed issue-32 protocol.

    Canceled observations remain explicit censoring, not imaginary flat exits.
    Returns are equal entry-quote-notional markouts; no cash balance, leverage,
    lot size, order submission, fill probability or account return is modeled.
    """
    code_hashes = _hashes()
    quality = summarize_ticks(capture)
    if quality["coins"] != list(COINS):
        raise ValueError("The probe requires the fixed eight-market universe in declared order")
    declared_at = cast(int, quality["declared_at_ms"])
    end = min(declared_at + 6 * BIN_MS, cast(int, quality["ended_at_ms"]))
    markets = {coin: _Market() for coin in COINS}
    previous_received: int | None = None
    previous_connection: int | None = None
    for record in iter_tick_records(capture):
        received = cast(int, record["received_ms"])
        connection = cast(int, record["connection"])
        kind = cast(str, record["kind"])
        interruption: str | None = None
        if previous_received is not None and received < previous_received:
            interruption = "receipt_regression"
        elif previous_connection is not None and connection != previous_connection:
            interruption = "connection_changed"
        elif kind in ("disconnect", "error", "connection_attempt", "connected"):
            interruption = kind
        previous_received, previous_connection = received, connection
        if interruption is not None:
            for market in markets.values():
                market.cancel(interruption)
                market.last = None
            continue
        if kind != "message":
            continue
        payload = cast(dict[str, object], record["payload"])
        if payload["channel"] != "l2Book":
            continue
        body = cast(dict[str, object], payload["data"])
        market = markets[cast(str, body["coin"])]
        if not declared_at <= received < end:
            market.exclude("outside_declared_hour")
            continue
        quote = _quote(body, received)
        if isinstance(quote, str):
            market.exclude(quote)
        else:
            _advance(market, quote, declared_at)
    results: dict[str, object] = {}
    for coin, market in markets.items():
        market.cancel("capture_ended")
        results[coin] = {
            **_metrics(market.observations),
            "signals": market.signals,
            "entries": market.entries,
            "valid_quotes": market.valid_quotes,
            "excluded_quotes": sum(market.exclusions.values()),
            "exclusions": market.exclusions,
            "censored_pending": market.censored_pending,
            "censored_active": market.censored_active,
            "cancellations": market.cancellations,
            "observations": market.observations,
            "bins": [
                {
                    "index": index,
                    "start_ms": declared_at + index * BIN_MS,
                    "end_ms": declared_at + (index + 1) * BIN_MS,
                    **_metrics([item for item in market.observations if item["bin"] == index]),
                }
                for index in range(6)
            ],
        }
    if code_hashes != _hashes():
        raise ValueError("Probe source changed during evaluation")
    return {
        "schema_version": 1,
        "classification": "fixed_delayed_queue_imbalance_quote_diagnostic",
        "source": SOURCE,
        "adaptation_not_exact_replication": True,
        "code_sha256": code_hashes,
        "declaration_sha256": quality["declaration_sha256"],
        "summary_sha256": quality["summary_sha256"],
        "capture_complete": quality["capture_complete"],
        "continuous_connection": quality["continuous_connection"],
        "rules": {
            "channel": "l2Book_top_level_only",
            "threshold": str(THRESHOLD),
            "delay_ms": DELAY_MS,
            "holding_ms": HOLD_MS,
            "maximum_source_age_gap_and_lateness_ms": MAX_AGE_MS,
            "maximum_pending_or_active_per_market": 1,
            "roundtrip_cost_stresses_bps": [9, 18],
            "bin_assignment": "signal_receipt_time",
        },
        "markets": results,
        "strategy_validation": False,
        "live_eligible": False,
        "limitations": [
            "The stock-market paper predicts the next price tick; these thresholds and horizons are our adaptation.",
            "Displayed bid/ask markouts are not fills, maker execution, account PnL, or consistent-return evidence.",
            "Missing exits and invalid/gapped quotes censor observations; completed-only statistics can be biased.",
            "The 9/18 bps stresses are not measured fees; funding, slippage and lot limits are unknown.",
            "Displayed top size is reported, not a guarantee that any order could trade that quantity.",
            "Six bins within one hour do not constitute an out-of-sample validation or independent trials.",
        ],
    }
