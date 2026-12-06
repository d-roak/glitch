"""Deterministic replay of predeclared public observations, without order submission."""

from __future__ import annotations

import hashlib
import json
import os
import re
import stat
from dataclasses import dataclass, field
from decimal import ROUND_DOWN, Decimal
from pathlib import Path
from typing import cast

from quant import data
from quant.batch import MARKETS

D = Decimal

FORWARD_PROTOCOL: dict[str, object] = {
    "version": 1,
    "initial_balance_usdc": "100",
    "entry_notional_usdc": "25",
    "candidate": "breakout_168_48",
    "controls": ["flat", "long", "short"],
    "cadence_ms": 3_600_000,
    "max_arrival_gap_ms": 3_720_000,
    "cost_cases": {
        "base": {
            "native_taker_fee_bps": "4.5",
            "rwa_taker_fee_bps": "9",
            "adverse_slippage_bps": "2",
            "discard_funding_receipts": False,
        },
        "stress": {
            "native_taker_fee_bps": "9",
            "rwa_taker_fee_bps": "27",
            "adverse_slippage_bps": "10",
            "discard_funding_receipts": True,
        },
    },
    "funding_valuation": "candle_high_for_debits_low_for_credits_proxy",
    "fill_model": "next_observed_book_full_depth_or_no_fill",
}


@dataclass(frozen=True)
class Frame:
    coin: str
    completed: int
    end: int
    candles: tuple[data.Candle, ...]
    funding: tuple[data.Funding, ...]
    book: dict[str, object]
    precision: int


@dataclass
class PositionInterval:
    quantity: Decimal
    entered_at: int
    entry_fee: Decimal
    exited_at: int | None = None
    funding: Decimal = D(0)
    closed_index: int | None = None


@dataclass
class Account:
    cash: Decimal = D(100)
    quantity: Decimal = D(0)
    entry: Decimal = D(0)
    fees: Decimal = D(0)
    funding: Decimal = D(0)
    closed: list[Decimal] = field(default_factory=list)
    positions: list[PositionInterval] = field(default_factory=list)
    fills: list[dict[str, object]] = field(default_factory=list)
    insolvent: bool = False


@dataclass
class MarketState:
    candles: dict[int, data.Candle] = field(default_factory=dict)
    funding: dict[int, data.Funding] = field(default_factory=dict)
    accounts: dict[str, dict[str, Account]] = field(
        default_factory=lambda: {
            case: {name: Account() for name in ("breakout_168_48", "flat", "long", "short")}
            for case in ("base", "stress")
        }
    )
    direction: int = 0
    last_frame: Frame | None = None
    pending: bool = False
    issues: set[str] = field(default_factory=set)
    accounting_complete: bool = True


def _read(path: Path) -> tuple[dict[str, object], str]:
    try:
        descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError as error:
        raise ValueError(f"Expected regular local declaration or snapshot file: {path.name}") from error
    with os.fdopen(descriptor, "rb") as handle:
        if not stat.S_ISREG(os.fstat(handle.fileno()).st_mode):
            raise ValueError(f"Expected regular local declaration or snapshot file: {path.name}")
        raw = handle.read(data.MAX_BYTES + 1)
    value = data._decode(raw)
    if not isinstance(value, dict):
        raise ValueError("Expected declaration or snapshot object")
    return cast(dict[str, object], value), hashlib.sha256(raw).hexdigest()


def _declaration(study: Path) -> tuple[dict[str, object], str]:
    row, digest = _read(study / "declaration.json")
    if "forward_protocol" not in row:
        raise ValueError("Study has no predeclared forward_protocol; old observations cannot be retrofitted")
    data._object(
        row,
        "schema_version classification network markets candidate controls warmup_hours minimum_horizon_days "
        "minimum_closed_positions_per_market minimum_horizon_is_not_sufficient_evidence max_book_age_ms "
        "max_future_clock_skew_ms snapshot_atomic live_eligible limitation code_sha256 declared_at_ms "
        "earliest_judgment_ms forward_protocol",
    )
    expected: dict[str, object] = {
        "schema_version": 1,
        "classification": "prospective_public_observations",
        "markets": [{"coin": market.coin, "asset_class": market.asset_class} for market in MARKETS],
        "candidate": "breakout_168_48",
        "controls": {"flat": 0, "long": 1, "short": -1},
        "warmup_hours": 180,
        "minimum_horizon_days": 90,
        "minimum_closed_positions_per_market": 30,
        "minimum_horizon_is_not_sufficient_evidence": True,
        "max_book_age_ms": 30_000,
        "max_future_clock_skew_ms": 2_000,
        "snapshot_atomic": False,
        "live_eligible": False,
        "forward_protocol": FORWARD_PROTOCOL,
    }
    for key, value in expected.items():
        if json.dumps(row[key], sort_keys=True) != json.dumps(value, sort_keys=True):
            raise ValueError(f"Declaration {key} differs from the frozen forward protocol")
    if not isinstance(row["network"], str) or row["network"] not in data.ENDPOINTS:
        raise ValueError("Declaration network must be mainnet or testnet")
    started = data._integer(row["declared_at_ms"], "declared_at_ms")
    if data._integer(row["earliest_judgment_ms"], "earliest_judgment_ms") != started + 90 * 24 * data.HOUR_MS:
        raise ValueError("Declaration judgment horizon must be 90 days")
    hashes = row["code_sha256"]
    required_hashes = {
        "forward.py",
        "observe.py",
        "data.py",
        "batch.py",
        "candidates.py",
        "experiment.py",
        "strategy.py",
        "paper.py",
        "statistics.py",
    }
    if not isinstance(hashes, dict) or not required_hashes <= hashes.keys():
        raise ValueError("Declaration requires frozen evaluator and collector code hashes")
    for filename, digest_value in hashes.items():
        if not isinstance(filename, str) or re.fullmatch(r"[a-z_]+\.py", filename) is None:
            raise ValueError("Code hash filename must be a local Python module")
        path = Path(__file__).with_name(filename)
        if not path.is_file() or digest_value != hashlib.sha256(path.read_bytes()).hexdigest():
            raise ValueError(f"Study code hash mismatch: {filename}; use the frozen code or a new study")
    return row, digest


def _dataset(value: object, *, coin: str, network: str, start: int, end: int, received: int) -> data.Dataset:
    row = data._object(
        value, "schema_version source network coin interval start_ms end_ms fetched_at_ms candles funding"
    )
    if type(row["schema_version"]) is not int or row["schema_version"] != 1:
        raise ValueError("History schema_version must be 1")
    if (row["source"], row["network"], row["coin"], row["interval"], row["start_ms"], row["end_ms"]) != (
        data.ENDPOINTS[network],
        network,
        coin,
        "1h",
        start,
        end,
    ):
        raise ValueError("History must match declared market, network and closed window")
    fetched = data._integer(row["fetched_at_ms"], "fetched_at_ms")
    if not end <= fetched <= received:
        raise ValueError("History fetch timestamp must be after its closed window and before receipt")
    candles: list[data.Candle] = []
    for value in data._list(row["candles"]):
        item = data._object(value, "start_ms end_ms open high low close volume trades")
        candles.append(
            data.Candle(
                data._integer(item["start_ms"], "start_ms"),
                data._integer(item["end_ms"], "end_ms"),
                data._decimal(item["open"], "open"),
                data._decimal(item["high"], "high"),
                data._decimal(item["low"], "low"),
                data._decimal(item["close"], "close"),
                data._decimal(item["volume"], "volume"),
                data._integer(item["trades"], "trades"),
            )
        )
    funding: list[data.Funding] = []
    for value in data._list(row["funding"]):
        item = data._object(value, "time_ms rate premium")
        funding.append(
            data.Funding(
                data._integer(item["time_ms"], "time_ms"),
                data._decimal(item["rate"], "rate"),
                data._decimal(item["premium"], "premium"),
            )
        )
    dataset = data.Dataset(network, coin, "1h", start, end, fetched, tuple(candles), tuple(funding))
    data.validate_dataset(dataset)
    return dataset


def _component(value: object, *, started: int, completed: int, fields: str) -> dict[str, object]:
    if not isinstance(value, dict) or value.get("status") not in ("observed", "unavailable"):
        raise ValueError("Component status must be observed or unavailable")
    row = data._object(
        value, "status requested_at_ms received_at_ms " + (fields if value["status"] == "observed" else "reason")
    )
    requested = data._integer(row["requested_at_ms"], "requested_at_ms")
    received = data._integer(row["received_at_ms"], "received_at_ms")
    if not started <= requested <= received <= completed:
        raise ValueError("Component timestamps must be ordered within the snapshot")
    return row


def _frames(snapshot: dict[str, object], declaration: dict[str, object], digest: str) -> list[Frame | None]:
    # Reuse the collector's boundary validators; this import avoids a declaration import cycle.
    from quant.observe import _book, _context

    data._object(
        snapshot,
        "schema_version classification network declaration_sha256 started_at_ms "
        "completed_at_ms closed_history_start_ms closed_history_end_ms earliest_judgment_ms "
        "complete snapshot_atomic live_eligible performance_evaluated limitation markets snapshot_file",
    )
    if type(snapshot["schema_version"]) is not int or snapshot["schema_version"] != 1:
        raise ValueError("Snapshot schema_version must be 1")
    for key in ("classification", "network", "earliest_judgment_ms"):
        if snapshot[key] != declaration[key]:
            raise ValueError(f"Snapshot {key} differs from declaration")
    if snapshot["declaration_sha256"] != digest:
        raise ValueError("Snapshot declaration hash mismatch")
    if any(snapshot[key] is not False for key in ("snapshot_atomic", "live_eligible", "performance_evaluated")):
        raise ValueError("Expected read-only non-atomic observation snapshot")
    started = data._integer(snapshot["started_at_ms"], "started_at_ms")
    completed = data._integer(snapshot["completed_at_ms"], "completed_at_ms")
    end = data._integer(snapshot["closed_history_end_ms"], "closed_history_end_ms")
    start = data._integer(snapshot["closed_history_start_ms"], "closed_history_start_ms")
    if not cast(int, declaration["declared_at_ms"]) <= started <= completed:
        raise ValueError("Snapshot must follow declaration and have ordered timestamps")
    if end != started // data.HOUR_MS * data.HOUR_MS or start != end - 180 * data.HOUR_MS:
        raise ValueError("Snapshot must contain exactly the preceding 180 closed hourly candles")
    markets = data._list(snapshot["markets"])
    if len(markets) != len(MARKETS):
        raise ValueError("Every declared market must remain present, including failed markets")
    result: list[Frame | None] = []
    for value, market in zip(markets, MARKETS, strict=True):
        row = data._object(value, "coin asset_class status context book history diagnostic pricing_session")
        if (row["coin"], row["asset_class"]) != (market.coin, market.asset_class):
            raise ValueError("Market identity/order differs from declaration")
        context = _component(
            row["context"],
            started=started,
            completed=completed,
            fields="metadata asset_context collateral_token source_timestamp_verified source_timestamp_remark",
        )
        book = _component(row["book"], started=started, completed=completed, fields="raw spread_bps")
        history = _component(row["history"], started=started, completed=completed, fields="provenance dataset")
        diagnostic = row["diagnostic"]
        if not isinstance(diagnostic, dict) or diagnostic.get("status") not in ("observed", "unavailable"):
            raise ValueError("Diagnostic status must be observed or unavailable")
        if diagnostic["status"] == "observed":
            checked_diagnostic = data._object(
                diagnostic,
                "status diagnostic_warmup_reset_direction observed_at_ms "
                "latest_closed_candle_end_ms continuous_position",
            )
            diagnostic_time = data._integer(checked_diagnostic["observed_at_ms"], "observed_at_ms")
            if (
                checked_diagnostic["continuous_position"] is not False
                or checked_diagnostic["latest_closed_candle_end_ms"] != end
                or not started <= diagnostic_time <= completed
                or type(checked_diagnostic["diagnostic_warmup_reset_direction"]) not in (int, float)
                or checked_diagnostic["diagnostic_warmup_reset_direction"] not in (-1, 0, 1)
            ):
                raise ValueError("Diagnostic must be a closed-history reset direction, not a continuous position")
        else:
            data._object(diagnostic, "status reason")
        session = data._object(row["pricing_session"], "status reason")
        if session["status"] != ("unknown" if ":" in market.coin else "not_applicable"):
            raise ValueError("No authoritative RWA session source is declared")
        full = all(component["status"] == "observed" for component in (context, book, history))
        if row["status"] != ("observed" if full else "partial"):
            raise ValueError("Market completeness does not match its components")
        if book["status"] == "observed":
            checked_book = _book(book["raw"], market.coin, cast(int, book["received_at_ms"]))
            if checked_book["spread_bps"] != book["spread_bps"]:
                raise ValueError("Book spread differs from raw levels")
        precision = 0
        if context["status"] == "observed":
            validated = _context(
                [
                    {"universe": [context["metadata"]], "collateralToken": context["collateral_token"]},
                    [context["asset_context"]],
                ],
                market.coin,
            )
            if any(
                json.dumps(context[key], sort_keys=True) != json.dumps(validated[key], sort_keys=True)
                for key in validated
            ):
                raise ValueError("Context differs from validated metadata")
            precision = cast(int, cast(dict[str, object], context["metadata"])["szDecimals"])
        dataset: data.Dataset | None = None
        if history["status"] == "observed":
            dataset = _dataset(
                history["dataset"],
                coin=market.coin,
                network=cast(str, declaration["network"]),
                start=start,
                end=end,
                received=cast(int, history["received_at_ms"]),
            )
        if full and dataset is not None:
            result.append(
                Frame(
                    market.coin,
                    completed,
                    end,
                    dataset.candles,
                    dataset.funding,
                    cast(dict[str, object], book["raw"]),
                    precision,
                )
            )
        else:
            result.append(None)
    if snapshot["complete"] is not all(frame is not None for frame in result):
        raise ValueError("Snapshot completeness does not match its markets")
    return result


def _price(book: dict[str, object], quantity: Decimal, slippage: Decimal) -> Decimal | None:
    side = data._list(data._list(book["levels"])[1 if quantity > 0 else 0])
    remaining, cost = abs(quantity), D(0)
    for value in side:
        row = data._object(value, "px sz n")
        size = min(remaining, data._decimal(row["sz"], "sz"))
        cost += size * data._decimal(row["px"], "px")
        remaining -= size
        if remaining == 0:
            return cost / abs(quantity) * (1 + (slippage if quantity > 0 else -slippage))
    return None


def _costs(coin: str, case: str) -> tuple[Decimal, Decimal]:
    values = cast(dict[str, dict[str, object]], FORWARD_PROTOCOL["cost_cases"])[case]
    fee = data._decimal(values["rwa_taker_fee_bps" if ":" in coin else "native_taker_fee_bps"], "fee") / 10_000
    return fee, data._decimal(values["adverse_slippage_bps"], "slippage") / 10_000


def _fill(account: Account, target: int, frame: Frame, case: str, issues: set[str]) -> None:
    fee, slip = _costs(frame.coin, case)
    current = 1 if account.quantity > 0 else -1 if account.quantity < 0 else 0
    if account.insolvent or current == target:
        return
    timestamp = cast(int, frame.book["time"])
    if account.quantity:
        price = _price(frame.book, -account.quantity, slip)
        if price is None:
            issues.add("insufficient_observed_depth")
            return
        charge = abs(account.quantity) * price * fee
        gross = account.quantity * (price - account.entry)
        account.cash += gross - charge
        account.fees += charge
        position = account.positions[-1]
        position.exited_at, position.closed_index = timestamp, len(account.closed)
        account.closed.append(gross - charge - position.entry_fee - position.funding)
        account.fills.append(
            {
                "time_ms": timestamp,
                "action": "close",
                "quantity": str(-account.quantity),
                "price": str(price),
                "fee_usdc": str(charge),
            }
        )
        account.quantity = D(0)
        if account.cash <= 0:
            account.insolvent = True
            issues.add("insolvent_paper_account")
            return
        # A reversal would reuse already consumed visible depth; defer its entry one observation.
        return
    if not target:
        return
    side = data._list(data._list(frame.book["levels"])[1 if target > 0 else 0])
    # Bound notional even when the visible depth costs more than the best quote.
    ceiling = max(data._decimal(data._object(level, "px sz n")["px"], "px") for level in side) * (1 + slip)
    quantity = (D(25) / ceiling).quantize(D(1).scaleb(-frame.precision), rounding=ROUND_DOWN) * target
    if not quantity:
        issues.add("entry_below_size_precision")
        return
    price = _price(frame.book, quantity, slip)
    if price is None:
        issues.add("insufficient_observed_depth")
        return
    notional = abs(quantity) * price
    if notional < 10:
        issues.add("entry_below_minimum_notional")
        return
    charge = notional * fee
    if notional + charge > account.cash:
        issues.add("entry_exceeds_available_equity")
        return
    account.cash -= charge
    account.fees += charge
    account.quantity, account.entry = quantity, price
    account.positions.append(PositionInterval(quantity, timestamp, charge))
    account.fills.append(
        {
            "time_ms": timestamp,
            "action": "open",
            "quantity": str(quantity),
            "price": str(price),
            "fee_usdc": str(charge),
        }
    )


def _advance(state: MarketState, frame: Frame, consecutive: bool) -> None:
    previous = state.last_frame
    for candle in frame.candles:
        old = state.candles.get(candle.start_ms)
        if old is not None and old != candle:
            raise ValueError("Previously observed candle was revised")
    for event in frame.funding:
        old_funding = state.funding.get(event.time_ms // data.HOUR_MS)
        if old_funding is not None and old_funding != event:
            raise ValueError("Previously observed funding was revised")
    if previous is not None and frame.candles[0].start_ms > previous.end:
        state.issues.add("unrecoverable_history_gap")
        state.accounting_complete = False
    for event, candle in zip(frame.funding, frame.candles, strict=True):
        if event.time_ms // data.HOUR_MS in state.funding:
            continue
        for case, accounts in state.accounts.items():
            for account in accounts.values():
                for position in account.positions:
                    if event.time_ms <= position.entered_at or (
                        position.exited_at is not None and event.time_ms > position.exited_at
                    ):
                        continue
                    signed_rate = position.quantity * event.rate
                    funding = signed_rate * (candle.high if signed_rate > 0 else candle.low)
                    if case == "stress":
                        funding = max(funding, D(0))
                    account.cash -= funding
                    account.funding += funding
                    position.funding += funding
                    if position.closed_index is not None:
                        account.closed[position.closed_index] -= funding
                    if account.cash <= 0:
                        account.insolvent = True
                        state.issues.add("insolvent_paper_account")
        state.funding[event.time_ms // data.HOUR_MS] = event
    for case, accounts in state.accounts.items():
        fee, slip = _costs(frame.coin, case)
        for account in accounts.values():
            marked = account.cash
            if account.quantity:
                exit_price = _price(frame.book, -account.quantity, slip)
                if exit_price is None:
                    state.issues.add("insufficient_observed_depth")
                    continue
                marked += account.quantity * (exit_price - account.entry) - abs(account.quantity) * exit_price * fee
            if marked <= 0 or account.cash <= 0:
                account.insolvent = True
                state.issues.add("insolvent_paper_account")
    if previous is not None and state.pending and consecutive and state.accounting_complete:
        if cast(int, frame.book["time"]) <= previous.completed:
            state.issues.add("arrival_book_predates_signal")
        else:
            for case, accounts in state.accounts.items():
                for name, account in accounts.items():
                    _fill(
                        account,
                        {"breakout_168_48": state.direction, "flat": 0, "long": 1, "short": -1}[name],
                        frame,
                        case,
                        state.issues,
                    )
    for candle in frame.candles:
        if candle.start_ms in state.candles:
            continue
        preceding = [
            state.candles[t]
            for t in range(candle.start_ms - 168 * data.HOUR_MS, candle.start_ms, data.HOUR_MS)
            if t in state.candles
        ]
        if len(preceding) == 168:
            if state.direction > 0 and candle.close < min(bar.low for bar in preceding[-48:]):
                state.direction = 0
            elif state.direction < 0 and candle.close > max(bar.high for bar in preceding[-48:]):
                state.direction = 0
            if state.direction == 0:
                if candle.close > max(bar.high for bar in preceding):
                    state.direction = 1
                elif candle.close < min(bar.low for bar in preceding):
                    state.direction = -1
        state.candles[candle.start_ms] = candle
    state.last_frame, state.pending = frame, True


def _report_account(account: Account, frame: Frame | None, case: str, complete: bool) -> dict[str, object]:
    complete = complete and not account.insolvent
    equity: Decimal | None = account.cash if complete else None
    if account.quantity:
        price: Decimal | None = None
        if frame is not None:
            fee, slip = _costs(frame.coin, case)
            price = _price(frame.book, -account.quantity, slip)
        if price is None or not complete:
            equity = None
        else:
            equity = account.cash + account.quantity * (price - account.entry) - abs(account.quantity) * price * fee
    return {
        "cash_usdc": str(account.cash),
        "modeled_liquidation_equity_usdc": str(equity) if equity is not None else None,
        "net_return": str(equity / 100 - 1) if equity is not None else None,
        "fees_paid_usdc": str(account.fees),
        "funding_debited_usdc": str(account.funding),
        "open_quantity": str(account.quantity),
        "open_position_censored": bool(account.quantity),
        "closed_positions": len(account.closed),
        "fully_accounted_closed_positions": sum(
            position.exited_at is not None and frame is not None and position.exited_at < frame.end and complete
            for position in account.positions
        ),
        "winning_closed_positions": sum(value > 0 for value in account.closed),
        "closed_position_net_usdc": [str(value) for value in account.closed],
        "fills": account.fills,
        "insolvent": account.insolvent,
    }


def evaluate_study(study: Path) -> dict[str, object]:
    """Replay a declared study without modifying its source files or contacting an API."""
    declaration, digest = _declaration(study)
    paths: list[tuple[int, Path]] = []
    for path in study.glob("snapshot-*.json"):
        match = re.fullmatch(r"snapshot-([0-9]+)-[a-f0-9]{32}\.json", path.name)
        if match is None:
            raise ValueError("Snapshot filename must contain its start timestamp and UUID")
        paths.append((int(match[1]), path))
    if not paths:
        raise ValueError("Study requires at least one observation snapshot")
    paths.sort(key=lambda value: (value[0], value[1].name))
    snapshot_hashes: list[dict[str, str]] = []
    states = {market.coin: MarketState() for market in MARKETS}
    previous_start: int | None = None
    previous_completed: int | None = None
    gaps: list[dict[str, int]] = []
    for filename_start, path in paths:
        snapshot, snapshot_hash = _read(path)
        if snapshot.get("snapshot_file") != path.name or snapshot.get("started_at_ms") != filename_start:
            raise ValueError("Snapshot filename differs from its recorded identity or start timestamp")
        frames = _frames(snapshot, declaration, digest)
        snapshot_hashes.append({"file": path.name, "sha256": snapshot_hash})
        started = cast(int, snapshot["started_at_ms"])
        completed = cast(int, snapshot["completed_at_ms"])
        consecutive = True
        if previous_start is not None and previous_completed is not None:
            if started // data.HOUR_MS <= previous_start // data.HOUR_MS or started <= previous_completed:
                raise ValueError("Duplicate observation hour or overlapping/disordered snapshot chronology")
            consecutive = (
                started // data.HOUR_MS == previous_start // data.HOUR_MS + 1 and started - previous_start <= 3_720_000
            )
            if not consecutive:
                gaps.append({"after_ms": previous_start, "before_ms": started})
        for market, frame in zip(MARKETS, frames, strict=True):
            state = states[market.coin]
            if not consecutive:
                state.issues.add("missing_or_late_observation")
            if frame is None:
                state.pending = False
                state.issues.add("partial_market_observation")
                continue
            _advance(state, frame, consecutive)
        previous_start, previous_completed = started, completed
    first_started = paths[0][0]
    last_started = paths[-1][0]
    horizon_met = last_started - first_started >= 90 * 24 * data.HOUR_MS
    reports: list[dict[str, object]] = []
    for market in MARKETS:
        state = states[market.coin]
        latest_complete = state.last_frame is not None and state.last_frame.completed == previous_completed
        if ":" in market.coin:
            state.issues.add("rwa_pricing_session_unknown")
        reports.append(
            {
                "coin": market.coin,
                "asset_class": market.asset_class,
                "signal_direction": state.direction,
                "issues": sorted(state.issues),
                "closed_history_accounting_complete": state.accounting_complete,
                "latest_observation_complete": latest_complete,
                "actual_costs_verified": False,
                "funding_coverage_through_arrival": False,
                "last_book_time_ms": state.last_frame.book["time"] if state.last_frame else None,
                "funding_history_end_ms": state.last_frame.end if state.last_frame else None,
                "cases": {
                    case: {
                        name: _report_account(
                            account, state.last_frame, case, state.accounting_complete and latest_complete
                        )
                        for name, account in accounts.items()
                    }
                    for case, accounts in state.accounts.items()
                },
            }
        )
    closed_met = all(
        sum(
            position.exited_at is not None
            and state.last_frame is not None
            and position.exited_at < state.last_frame.end
            and state.accounting_complete
            for position in state.accounts[case]["breakout_168_48"].positions
        )
        >= 30
        for state in states.values()
        for case in ("base", "stress")
    )
    return {
        "classification": "prospective_paper_replay",
        "declaration_sha256": digest,
        "snapshot_hashes": snapshot_hashes,
        "observations": len(paths),
        "missing_or_late_observations": gaps,
        "minimum_horizon_met": horizon_met,
        "minimum_closed_positions_met": closed_met,
        "evidence_sufficient": horizon_met and closed_met and all(not state.issues for state in states.values()),
        "consistent_return_demonstrated": False,
        "live_eligible": False,
        "performance_evaluated": True,
        "markets": reports,
        "remarks": [
            "Each market, strategy and cost case is an independent 100USDC paper account, not one portfolio.",
            "Warmup creates indicator state only. Entries use a subsequent observed book; "
            "missing observations never imply fills.",
            "Funding uses candle-high debit/candle-low credit proxies, not historical oracle prices; "
            "actual costs remain unverified.",
            "The final current-hour funding settlement is outside closed-history coverage; "
            "liquidation equity is a model estimate.",
            "Visible depth is assumed accessible at receipt; queue competition and book changes are not observed.",
            "Open positions stay open and censored; liquidation marks reserve hypothetical exit fees "
            "and slippage, without fake closures.",
            "RWA sessions and oracle-source freshness remain unknown; no strategy is approved for real trading.",
        ],
    }
